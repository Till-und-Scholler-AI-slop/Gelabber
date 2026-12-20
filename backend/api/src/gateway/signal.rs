//! Voice presence on `op: "sig"` (issue #10).
//!
//! Session is already on the socket. Join checks membership, `join_voice`,
//! and a voice channel. Frames stay off the chat stream (`op: "e"`).
//! SDP and ICE are not accepted here — the media socket is the only path.

use uuid::Uuid;

use super::hub::ConnId;
use super::protocol::{ClientFrame, ModeratorFlag, ServerFrame, SigEvent, SigKind, TrackKind};
use crate::auth::user::User;
use crate::error::ApiError;
use crate::servers::channel::{Channel, ChannelKind};
use crate::servers::membership;
use crate::servers::permissions::Permission;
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
    out: &'a mut Out,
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
        out,
    };
    if let Err(err) = membership::lock_server_conn(call.db, server_id, false).await {
        return reject(&mut call, err).await;
    }
    match kind {
        SigKind::J => join(&mut call).await,
        SigKind::L => leave(&mut call).await,
        SigKind::P | SigKind::U => publish(&mut call).await,
        SigKind::M | SigKind::D => mute_deafen(&mut call).await,
        SigKind::R | SigKind::Sm | SigKind::Sd => bad(&mut call).await,
        SigKind::W => watch(&mut call).await,
    }
}

async fn join(call: &mut Call<'_>) -> Result<(), ApiError> {
    let limit =
        match authorize_join(&mut *call.db, call.user.id, call.server_id, call.channel_id).await {
            Ok(limit) => limit,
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
            limit,
        )
        .await;
    let joined = match seated {
        Ok(joined) => joined,
        Err(err @ ApiError::ChannelFull) => return reject(call, err).await,
        Err(err) => return Err(err),
    };
    membership::touch(&mut *call.db, server, user).await?;
    // Nobody there, not even this user on another device or a socket from
    // before a reconnect: a call begins, and those who asked hear of it by
    // push (#616).
    if joined.opened {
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

async fn leave(call: &mut Call<'_>) -> Result<(), ApiError> {
    if !require_room(call).await? {
        return Ok(());
    }
    let _ = call
        .state
        .gateway
        .leave_voice(call.conn, call.user.id, call.server_id, call.channel_id)
        .await?;
    Ok(())
}

async fn require_room(call: &mut Call<'_>) -> Result<bool, ApiError> {
    if let Err(err) =
        authorize_join(&mut *call.db, call.user.id, call.server_id, call.channel_id).await
    {
        reject(call, err).await?;
        return Ok(false);
    }
    if call
        .state
        .gateway
        .in_voice(call.conn, call.server_id, call.channel_id)
        .await
    {
        return Ok(true);
    }
    send_err(
        call.out,
        "bad_request",
        Some(call.server_id),
        Some(call.channel_id),
    )
    .await?;
    Ok(false)
}

async fn publish(call: &mut Call<'_>) -> Result<(), ApiError> {
    if !require_room(call).await? {
        return Ok(());
    }
    let Some(track) = call.track else {
        return bad(call).await;
    };
    // The microphone (`a`) needs `speak`, the room's "who speaks" list
    // (GEL-92) and no moderator's mute (GEL-145), the camera (`v`) `camera`,
    // going live (a screen `s` and its sound) `go_live`. Stopping is free.
    if call.kind == SigKind::P {
        let needed = match track {
            TrackKind::A => Permission::Speak,
            TrackKind::V => Permission::Camera,
            TrackKind::S | TrackKind::Sa => Permission::GoLive,
        };
        let member = match membership::load(&mut *call.db, call.server_id, call.user.id).await {
            Ok(member) => member,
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
    if track == TrackKind::S && call.kind == SigKind::P {
        crate::push::voice::live(call.state, call.user, call.server_id, call.channel_id);
    }
    Ok(())
}

async fn mute_deafen(call: &mut Call<'_>) -> Result<(), ApiError> {
    if !require_room(call).await? {
        return Ok(());
    }
    let Some(on) = call.on else {
        return bad(call).await;
    };
    let ok = if call.kind == SigKind::M {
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
    if !require_room(call).await? {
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
    let code = match err {
        ApiError::ChannelFull => {
            let frame = ServerFrame::channel_full(call.server_id, call.channel_id);
            call.out.push(frame);
            return Ok(());
        }
        ApiError::NotFound => "not_found",
        ApiError::Forbidden(_) => "forbidden",
        ApiError::BadRequest(_) => "bad_request",
        ApiError::ServerBlocked => "server_blocked",
        ApiError::TimedOut { .. } => "timed_out",
        ApiError::WaitingPeriod { .. } => "waiting_period",
        other => return Err(other),
    };
    send_err(call.out, code, Some(call.server_id), Some(call.channel_id)).await
}

/// The user limit the join is held to ([`membership::Membership::user_limit`]).
async fn authorize_join(
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    server_id: Uuid,
    channel_id: Uuid,
) -> Result<Option<i16>, ApiError> {
    let member = membership::load(&mut *db, server_id, user_id).await?;
    member.require(Permission::JoinVoice)?;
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
    Ok(member.user_limit(&channel))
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
