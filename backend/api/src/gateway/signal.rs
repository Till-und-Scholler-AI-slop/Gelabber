//! Voice presence on `op: "sig"` (issue #10).
//!
//! Session is already on the socket. Join checks membership, `join_voice`,
//! and a voice channel. With `s` = `c` it is the call of a DM or group
//! (GEL-322), where every member may do everything. Frames stay off the chat
//! stream (`op: "e"`).
//! SDP and ICE are not accepted here — the media socket is the only path.

use uuid::Uuid;

use super::hub::ConnId;
use super::leases::{ROOM_SEATS, SeatChange, StatusChange};
use super::protocol::{
    ClientFrame, LiveLimit, Moderated, ModeratorFlag, ServerFrame, SigEvent, SigKind, TrackKind,
};
use crate::auth::user::User;
use crate::dms::calls;
use crate::error::{ApiError, CALL_OVER, CALL_UNAVAILABLE, CHANNEL_FULL, RULES_NOT_ACCEPTED};
use crate::servers::channel::{Channel, ChannelKind};
use crate::servers::membership::{self, Membership};
use crate::servers::permissions::Permission;
use crate::servers::rules;
use crate::servers::stats;
use crate::servers::validate;
use crate::servers::voice_moderation;
use crate::state::AppState;

/// The frames this socket gets back. The caller writes them once the frame's
/// transaction has ended, so no row lock waits on the client reading them.
type Out = Vec<ServerFrame>;

struct Call<'a> {
    state: &'a AppState,
    db: &'a mut sqlx::PgConnection,
    user: &'a User,
    conn: ConnId,
    server_id: Uuid,
    channel_id: Uuid,
    kind: SigKind,
    track: Option<TrackKind>,
    on: Option<bool>,
    owner: Option<Uuid>,
    /// The join moves the call here (GEL-304).
    take_over: bool,
    /// The seat of the room view to take (GEL-205).
    seat: Option<u8>,
    /// What limits the own Live (GEL-226).
    limit: Option<LiveLimit>,
    /// The join may start a conversation's call and ring (GEL-322).
    ring: bool,
    out: &'a mut Out,
}

impl Call<'_> {
    /// The call of a DM or group.
    fn in_conversation(&self) -> bool {
        self.server_id == self.channel_id
    }
}

pub async fn handle(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    user: &User,
    conn: ConnId,
    frame: ClientFrame,
    out: &mut Out,
) -> Result<(), ApiError> {
    let ClientFrame::Sig {
        s,
        c,
        t,
        k,
        on,
        o,
        x,
        seat,
        r,
        ring,
    } = frame
    else {
        return send_err(out, "bad_request", None, None).await;
    };
    let (Some(server_id), Some(channel_id), Some(kind)) = (s, c, t) else {
        return send_err(out, "bad_request", s, c).await;
    };

    let mut call = Call {
        state,
        db,
        user,
        conn,
        server_id,
        channel_id,
        kind,
        track: k,
        on,
        owner: o,
        take_over: x,
        seat,
        limit: r,
        ring,
        out,
    };
    if !call.in_conversation()
        && let Err(err) = membership::lock_server_conn(call.db, server_id, false).await
    {
        return reject(&mut call, err).await;
    }
    match kind {
        SigKind::J if call.in_conversation() => join_conversation(&mut call).await,
        SigKind::J => join(&mut call).await,
        SigKind::L => leave(&mut call).await,
        SigKind::P | SigKind::U => publish(&mut call).await,
        SigKind::M | SigKind::D => mute_deafen(&mut call).await,
        SigKind::R | SigKind::Sm | SigKind::Sd => bad(&mut call).await,
        SigKind::W => watch(&mut call).await,
        // A conversation has no room view.
        SigKind::Seat if call.in_conversation() => bad(&mut call).await,
        SigKind::Seat => take_seat(&mut call).await,
        SigKind::Q => limit_live(&mut call).await,
    }
}

async fn join(call: &mut Call<'_>) -> Result<(), ApiError> {
    let room = match authorize_join(
        call.state,
        &mut *call.db,
        call.user.id,
        call.server_id,
        call.channel_id,
    )
    .await
    {
        Ok(room) => room,
        Err(err) => return reject(call, err).await,
    };

    call.state
        .gateway
        .bind_server(call.conn, &mut *call.db, call.server_id, call.user.id)
        .await?;
    let (conn, user, server, channel) = (call.conn, call.user.id, call.server_id, call.channel_id);
    // Read under the server lock a moderator's change takes too (GEL-145).
    let moderated = voice_moderation::load(&mut *call.db, server, user).await?;
    let seated = call
        .state
        .gateway
        .seat_voice(
            conn,
            user,
            server,
            channel,
            call.take_over,
            moderated,
            room.limit,
        )
        .await;
    let joined = match seated {
        Ok(joined) => joined,
        Err(err @ ApiError::ChannelFull) => return reject(call, err).await,
        Err(err) => return Err(err),
    };
    stats::active(&mut *call.db, server, user).await?;
    membership::touch(&mut *call.db, server, user).await?;
    // Nobody there, not even this user on another device or a socket from
    // before a reconnect: a call begins, and those who asked hear of it by
    // push (#616). Idle members in the AFK channel are no call.
    if joined.opened && !room.afk {
        crate::push::voice::started(call.state, call.user, call.server_id, call.channel_id);
    }
    call.out
        .extend(joined.snapshot.into_iter().map(ServerFrame::sig));
    // The joining socket locks its microphone or sound at once.
    for (flag, on) in [
        (ModeratorFlag::Mute, moderated.muted),
        (ModeratorFlag::Deafen, moderated.deafened),
    ] {
        if on {
            call.out.push(ServerFrame::sig(SigEvent::moderator(
                flag, server, channel, user, true,
            )));
        }
    }
    Ok(())
}

/// Joins the call of a DM or group, or starts it (GEL-322).
async fn join_conversation(call: &mut Call<'_>) -> Result<(), ApiError> {
    let (state, conn, user, channel) = (call.state, call.conn, call.user, call.channel_id);
    let admission = match calls::admit(state, &mut *call.db, channel, user.id, call.ring).await {
        Ok(admission) => admission,
        Err(err) => return reject(call, err).await,
    };
    let joined = state
        .gateway
        .seat_voice(
            conn,
            user.id,
            channel,
            channel,
            call.take_over,
            Moderated::default(),
            None,
        )
        .await?;
    if let Err(err) = calls::seated(state, &mut *call.db, channel, user, admission).await {
        // No seat without the call it is in.
        let gateway = &state.gateway;
        let _ = gateway.leave_voice(conn, user.id, channel, channel).await;
        return Err(err);
    }
    call.out
        .extend(joined.snapshot.into_iter().map(ServerFrame::sig));
    Ok(())
}

async fn leave(call: &mut Call<'_>) -> Result<(), ApiError> {
    if require_room(call).await?.is_none() {
        return Ok(());
    }
    let _ = call
        .state
        .gateway
        .leave_voice(call.conn, call.user.id, call.server_id, call.channel_id)
        .await?;
    Ok(())
}

async fn require_room(call: &mut Call<'_>) -> Result<Option<Room>, ApiError> {
    let room = match authorize_join(
        call.state,
        &mut *call.db,
        call.user.id,
        call.server_id,
        call.channel_id,
    )
    .await
    {
        Ok(room) => room,
        Err(err) => {
            reject(call, err).await?;
            return Ok(None);
        }
    };
    if call
        .state
        .gateway
        .in_voice(call.conn, call.server_id, call.channel_id)
        .await
    {
        return Ok(Some(room));
    }
    send_err(
        call.out,
        "bad_request",
        Some(call.server_id),
        Some(call.channel_id),
    )
    .await?;
    Ok(None)
}

async fn publish(call: &mut Call<'_>) -> Result<(), ApiError> {
    if require_room(call).await?.is_none() {
        return Ok(());
    }
    let Some(track) = call.track else {
        return bad(call).await;
    };
    // The microphone (`a`) needs `speak`, the room's "who speaks" list
    // (GEL-92) and no moderator's mute (GEL-145), the camera (`v`) `camera`,
    // going live (a screen `s` and its sound) `go_live`. Stopping is free.
    if call.kind == SigKind::P && !call.in_conversation() {
        let needed = match track {
            TrackKind::A => Permission::Speak,
            TrackKind::V => Permission::Camera,
            TrackKind::S | TrackKind::Sa => Permission::GoLive,
        };
        let member = match membership::load(&mut *call.db, call.server_id, call.user.id).await {
            Ok(member) => member.in_call(),
            Err(err) => return reject(call, err).await,
        };
        if let Err(err) = member.require(needed) {
            return reject(call, err).await;
        }
        if track == TrackKind::A {
            let moderated = voice_moderation::load(&mut *call.db, call.server_id, call.user.id);
            if moderated.await?.muted {
                let err = ApiError::Forbidden("A moderator muted you in this server.");
                return reject(call, err).await;
            }
            let channel = match load_channel(&mut *call.db, call.server_id, call.channel_id).await {
                Ok(channel) => channel,
                Err(err) => return reject(call, err).await,
            };
            if !member.talks_in(&channel) {
                let err = ApiError::Forbidden("Only some roles can speak in this channel.");
                return reject(call, err).await;
            }
        }
    }
    let ok = call
        .state
        .gateway
        .set_voice_pub(
            call.conn,
            call.user.id,
            call.server_id,
            call.channel_id,
            track,
            call.kind == SigKind::P,
        )
        .await?;
    if !ok {
        return bad(call).await;
    }
    // A Live began: the closed apps hear of it by push (#616).
    if track == TrackKind::S && call.kind == SigKind::P && !call.in_conversation() {
        crate::push::voice::live(call.state, call.user, call.server_id, call.channel_id);
    }
    Ok(())
}

async fn mute_deafen(call: &mut Call<'_>) -> Result<(), ApiError> {
    let Some(room) = require_room(call).await? else {
        return Ok(());
    };
    let Some(on) = call.on else {
        return bad(call).await;
    };
    let ok = if call.kind == SigKind::M {
        // Nobody is unmuted in the AFK channel, whatever their client shows.
        let on = on || room.afk;
        call.state
            .gateway
            .set_voice_mute(call.conn, call.user.id, call.server_id, call.channel_id, on)
            .await?
    } else {
        call.state
            .gateway
            .set_voice_deafen(call.conn, call.user.id, call.server_id, call.channel_id, on)
            .await?
    };
    if !ok {
        return bad(call).await;
    }
    Ok(())
}

/// Watching needs only a seat in the room, like receiving a camera: the
/// owner need not be live or present. The intent outlives a restarted Live,
/// as the media service's grant does; that service still enforces it.
async fn watch(call: &mut Call<'_>) -> Result<(), ApiError> {
    if require_room(call).await?.is_none() {
        return Ok(());
    }
    let (Some(owner), Some(on)) = (call.owner, call.on) else {
        return bad(call).await;
    };
    if !matches!(call.track, None | Some(TrackKind::S)) || owner == call.user.id {
        return bad(call).await;
    }
    let ok = call
        .state
        .gateway
        .set_voice_watch(
            call.conn,
            call.user.id,
            call.server_id,
            call.channel_id,
            owner,
            on,
        )
        .await?;
    if !ok {
        return bad(call).await;
    }
    Ok(())
}

/// What limits the own Live (GEL-226): only from the seat that is live.
async fn limit_live(call: &mut Call<'_>) -> Result<(), ApiError> {
    if require_room(call).await?.is_none() {
        return Ok(());
    }
    let ok = call
        .state
        .gateway
        .set_live_limit(
            call.conn,
            call.user.id,
            call.server_id,
            call.channel_id,
            call.limit,
        )
        .await?;
    if !ok {
        return bad(call).await;
    }
    Ok(())
}

/// Moves to another seat of the room view (GEL-205). Being in the channel is
/// enough; a seat someone else has stays theirs.
async fn take_seat(call: &mut Call<'_>) -> Result<(), ApiError> {
    if require_room(call).await?.is_none() {
        return Ok(());
    }
    let Some(seat) = call.seat.filter(|seat| *seat < ROOM_SEATS) else {
        return bad(call).await;
    };
    let (server, channel) = (call.server_id, call.channel_id);
    let change = call
        .state
        .gateway
        .take_room_seat(call.user.id, server, channel, seat)
        .await?;
    let refused = match change {
        SeatChange::Done => return Ok(()),
        SeatChange::Taken => "conflict",
        SeatChange::Limited => "rate_limited",
    };
    call.out
        .push(ServerFrame::voice_seat_refused(refused, server, channel));
    Ok(())
}

/// A `vst` frame (GEL-162): sets the status of voice channel `c`, or clears
/// it without a text. Whoever sits there may, on any of their devices; from
/// outside, those who manage channels or moderate members may clear it.
pub async fn set_status(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    user: &User,
    (server_id, channel_id): (Uuid, Uuid),
    text: Option<String>,
    out: &mut Out,
) -> Result<(), ApiError> {
    let refused = |code| ServerFrame::voice_status_refused(code, server_id, channel_id);
    let Some(text) = validate::voice_status(text.as_deref().unwrap_or_default()) else {
        out.push(refused("bad_request"));
        return Ok(());
    };
    let authorized =
        authorize_status(state, db, user.id, server_id, channel_id, text.is_none()).await;
    let clears = match authorized {
        Ok(clears) => clears,
        Err(err) => {
            let code = refusal(err)?;
            out.push(refused(code));
            return Ok(());
        }
    };
    let change = state
        .gateway
        .set_voice_status(user.id, server_id, channel_id, text, clears)
        .await?;
    match change {
        StatusChange::Done => {}
        StatusChange::Outside => out.push(refused("forbidden")),
        StatusChange::Limited => out.push(refused("rate_limited")),
    }
    Ok(())
}

/// Whether the caller may clear the channel's status without a seat there.
/// Everything else needs the seat, and the right to be in it.
async fn authorize_status(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    server_id: Uuid,
    channel_id: Uuid,
    clear: bool,
) -> Result<bool, ApiError> {
    membership::lock_server_conn(db, server_id, false).await?;
    let member = membership::load(&mut *db, server_id, user_id).await?;
    let manages = [Permission::ManageChannels, Permission::ModerateMembers]
        .into_iter()
        .any(|permission| member.require(permission).is_ok());
    if clear && manages {
        voice_channel(db, &member, server_id, channel_id).await?;
        return Ok(true);
    }
    authorize_join(state, db, user_id, server_id, channel_id).await?;
    Ok(false)
}

async fn bad(call: &mut Call<'_>) -> Result<(), ApiError> {
    send_err(
        call.out,
        "bad_request",
        Some(call.server_id),
        Some(call.channel_id),
    )
    .await
}

async fn reject(call: &mut Call<'_>, err: ApiError) -> Result<(), ApiError> {
    let reason = match err {
        ApiError::ChannelFull => Some(CHANNEL_FULL),
        ApiError::RulesNotAccepted => Some(RULES_NOT_ACCEPTED),
        ApiError::CallUnavailable => Some(CALL_UNAVAILABLE),
        ApiError::CallOver => Some(CALL_OVER),
        ApiError::Blocked | ApiError::PeerDeleted => Some(err.code()),
        _ => None,
    };
    if let Some(reason) = reason {
        let frame = ServerFrame::join_refused(reason, call.server_id, call.channel_id);
        call.out.push(frame);
        return Ok(());
    }
    let code = refusal(err)?;
    send_err(call.out, code, Some(call.server_id), Some(call.channel_id)).await
}

/// The `err` code that refuses a frame, or an error that is no refusal.
fn refusal(err: ApiError) -> Result<&'static str, ApiError> {
    Ok(match err {
        ApiError::NotFound => "not_found",
        ApiError::Forbidden(_) | ApiError::RulesNotAccepted => "forbidden",
        ApiError::BadRequest(_) => "bad_request",
        ApiError::ServerBlocked => "server_blocked",
        ApiError::TimedOut { .. } => "timed_out",
        ApiError::WaitingPeriod { .. } => "waiting_period",
        other => return Err(other),
    })
}

/// A voice channel the caller may be in.
struct Room {
    /// The user limit the join is held to
    /// ([`membership::Membership::user_limit`]).
    limit: Option<i16>,
    /// The server's AFK channel (GEL-198).
    afk: bool,
}

/// Whether the caller may be in the voice channel: may join it, or sits
/// there already and may stay.
async fn authorize_join(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    server_id: Uuid,
    channel_id: Uuid,
) -> Result<Room, ApiError> {
    if server_id == channel_id {
        calls::authorize(db, channel_id, user_id).await?;
        return Ok(Room {
            limit: None,
            afk: false,
        });
    }
    let member = membership::load(&mut *db, server_id, user_id).await?;
    let member = rules::in_call(state, member, channel_id).await?;
    member.require(Permission::JoinVoice)?;
    let channel = voice_channel(db, &member, server_id, channel_id).await?;
    Ok(Room {
        limit: member.user_limit(&channel),
        afk: member.is_afk_channel(channel.id),
    })
}

/// The voice channel, as far as `member` sees it.
async fn voice_channel(
    db: &mut sqlx::PgConnection,
    member: &Membership,
    server_id: Uuid,
    channel_id: Uuid,
) -> Result<Channel, ApiError> {
    let channel = load_channel(db, server_id, channel_id).await?;
    // A room the caller cannot see is as unknown as a missing one.
    if !member.sees(&channel) {
        return Err(ApiError::NotFound);
    }
    if channel.kind != ChannelKind::Voice {
        return Err(ApiError::BadRequest(
            "Voice signaling is for voice channels.".into(),
        ));
    }
    Ok(channel)
}

async fn load_channel(
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
    channel_id: Uuid,
) -> Result<Channel, ApiError> {
    sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        crate::servers::channel::channel_columns!(),
        " FROM channels c WHERE c.id = $1 AND c.server_id = $2"
    ))
    .bind(channel_id)
    .bind(server_id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::NotFound)
}

async fn send_err(
    out: &mut Out,
    code: &'static str,
    server_id: Option<Uuid>,
    channel_id: Option<Uuid>,
) -> Result<(), ApiError> {
    out.push(ServerFrame::error(code, server_id, channel_id));
    Ok(())
}
