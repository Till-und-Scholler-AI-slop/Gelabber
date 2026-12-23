//! Pushes about voice channels (#616).
//!
//! **Live.** The pages announce someone going live with a notice
//! (`web/src/voice/liveNotices.ts`); with the app closed nobody heard of it.
//! A Live pushes by the same rule (GEL-235): the member's own choice for
//! the server (`live` on its setting) decides when there is one, whatever
//! the level. Without one, a Live reaches who has the account's Live
//! notices on and is at "all" for the voice channel: its level as for a
//! message of its chat (GEL-512), else its category's (GEL-171), else the
//! server's, else the server's default level (GEL-203). Never where the
//! voice channel, its category or the server is muted, not the people in a
//! voice channel of that server, whose app shows it, and nobody who uses the
//! app right now. Once per streamer and server in [`LIVE_COOLDOWN`], and the
//! push service keeps it only [`LIVE_TTL`]: a Live heard of an hour late is
//! over.
//!
//! **A call begins.** Someone sits down in a voice channel nobody was in.
//! The pages have no notice for that (the channel list shows it), so this
//! push is for those who asked for it: `voice` on their setting for the
//! server, off by default, whatever their level. The same people are left
//! out, and it wakes a sleeping phone (`Urgency: high`): who asked to be
//! called wants to hear it while the call lasts. Once per voice channel in
//! [`STARTED_COOLDOWN`], so someone who drops out and comes back does not
//! ring twice.
//!
//! **A ring.** Someone in a voice channel rings one member into it
//! (GEL-202, [`crate::servers::ring`]): named, they hear it whatever they
//! chose for the server. The push service keeps it as long as the notice in
//! the app shows, and a tap joins the call. Once they answer it on one
//! device, the others close theirs ([`ring_over`]).
//!
//! **A call.** Someone calls in a DM or group (GEL-322,
//! [`crate::dms::calls`]): as a ring, but kept only as long as the call
//! rings, and closed as well when the call ends.

use std::time::Duration;

use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use sqlx::FromRow;
use tracing::{debug, warn};
use uuid::Uuid;

use super::{
    APPLE_ENDPOINT, Extras, Held, Kind, MAX_RECIPIENTS, Payload, Push, Recalling, Target,
    close_shown, keep_receipts, navigate, own_targets, send, settle, shown_person,
};
use crate::{
    auth::user::User,
    dms::calls,
    error::ApiError,
    i18n::{self, ChannelName, Locale},
    messages::Author,
    servers::{permissions::Permission, ring},
    state::AppState,
};

/// One Live push per streamer and server in this long, as the pages hold
/// their notice.
const LIVE_COOLDOWN: Duration = Duration::from_secs(30 * 60);

/// How long a push service keeps a Live push for a phone it cannot reach.
const LIVE_TTL: Duration = Duration::from_secs(10 * 60);

/// One "a call began" push per voice channel in this long.
const STARTED_COOLDOWN: Duration = Duration::from_secs(10 * 60);

/// What a voice push is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Occasion {
    Live,
    Started,
}

/// After `who` sat down in a voice channel nobody else was in: push it in
/// the background to those who asked.
pub fn started(state: &AppState, who: &User, server: Uuid, channel: Uuid) {
    if state.push.is_none()
        || state
            .limiter
            .hit("push-call", &channel.to_string(), 1, STARTED_COOLDOWN)
            .is_err()
    {
        return;
    }
    announce(state, who, server, channel, Occasion::Started);
}

/// After `who` started a Live in the voice channel: push it in the
/// background.
pub fn live(state: &AppState, who: &User, server: Uuid, channel: Uuid) {
    if state.push.is_none() {
        return;
    }
    if state
        .limiter
        .hit(
            "push-live",
            &format!("{server}:{}", who.id),
            1,
            LIVE_COOLDOWN,
        )
        .is_err()
    {
        return;
    }
    announce(state, who, server, channel, Occasion::Live);
}

fn announce(state: &AppState, who: &User, server: Uuid, channel: Uuid, occasion: Occasion) {
    let Some(push) = state.push.clone() else {
        return;
    };
    let Ok(slot) = push.channel_deliveries.clone().try_acquire_owned() else {
        state.metrics.rate_limited("push_dropped");
        return;
    };
    let state = state.clone();
    let (who, name) = (who.id, who.name.clone());
    tokio::spawn(async move {
        if let Err(err) = deliver(&state, &push, who, &name, server, channel, occasion).await {
            debug!(error = err.code(), ?occasion, "voice push not sent");
        }
        drop(slot);
    });
}

/// The voice channel a push is about and its server's name.
#[derive(FromRow)]
struct VoicePlace {
    #[sqlx(flatten)]
    voice: ChannelName,
    server_name: String,
}

async fn deliver(
    state: &AppState,
    push: &Push,
    who: Uuid,
    name: &str,
    server: Uuid,
    channel: Uuid,
    occasion: Occasion,
) -> Result<(), ApiError> {
    let Some(VoicePlace { voice, server_name }) = sqlx::query_as(
        "SELECT c.name, c.starter_key, s.name AS server_name FROM channels c
         JOIN servers s ON s.id=c.server_id AND s.blocked_at IS NULL
         WHERE c.id=$1 AND c.server_id=$2 AND c.kind='voice'",
    )
    .bind(channel)
    .bind(server)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(());
    };
    // Members who see the voice channel and may join it: for a Live those
    // who mute neither the channel nor the server and chose Lives for the
    // server, or made no choice there, keep the account's Live notices on
    // and are at "all" (the channel's level winning over its category's,
    // GEL-171, that over the server's, GEL-512, and the server's default
    // level over all missing, GEL-203); for a call those who asked on the
    // server's setting and do not mute the server. A muted category holds
    // back both. Live sessions only, not from someone the recipient blocks
    // (#565), not in Do not disturb (#590). More than `MAX_RECIPIENTS` of
    // them are a crowd, as for `@everyone`: only those who chose themselves
    // stay, and if they are still more, nobody is paged.
    let targets: Vec<Target> = sqlx::query_as(concat!(
        "WITH hearing AS MATERIALIZED (
            SELECT m.user_id,
                   ($5 OR ss.live IS TRUE OR COALESCE(cs.level, gs.level, ss.level) IS NOT NULL) AS chose
            FROM server_members m
            JOIN servers sv ON sv.id=m.server_id
            JOIN users u ON u.id=m.user_id
            LEFT JOIN notification_settings ss ON ss.user_id=m.user_id
              AND ss.scope_kind='server' AND ss.scope_id=m.server_id
            LEFT JOIN notification_settings cs ON cs.user_id=m.user_id
              AND cs.scope_kind='channel' AND cs.scope_id=$3
            LEFT JOIN channels ch ON ch.id=$3
            LEFT JOIN notification_settings gs ON gs.user_id=m.user_id
              AND gs.scope_kind='category' AND gs.scope_id=ch.category_id
            WHERE m.server_id=$1 AND m.user_id<>$2
              AND channel_visible_to($3, m.user_id)
              AND (m.user_id=sv.owner_id
                   OR server_member_bits(m.server_id, m.user_id) & $4 <> 0)
              AND CASE WHEN $5 THEN ss.voice IS TRUE
                  ELSE COALESCE(ss.live, u.live_notices
                           AND COALESCE(cs.level, gs.level, ss.level, sv.default_notify_level)='all')
                       AND NOT (cs.muted IS TRUE
                                AND (cs.muted_until IS NULL OR cs.muted_until>now()))
                  END
              AND NOT (ss.muted IS TRUE AND (ss.muted_until IS NULL OR ss.muted_until>now()))
              AND NOT EXISTS (SELECT 1 FROM user_blocks b
                              WHERE b.blocker_id=m.user_id AND b.blocked_id=$2)
              AND NOT ",
        crate::category_mutes!(),
        " AND NOT ",
        crate::dnd_active!(),
        "), picked AS (
            SELECT user_id FROM hearing
            WHERE chose OR (SELECT count(*) FROM hearing) <= $6
            LIMIT $6 + 1)
         SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale
         FROM picked h
         JOIN push_subscriptions p ON p.user_id=h.user_id
         JOIN sessions s ON s.token_hash=p.session_hash AND s.expires_at>now()
         JOIN users u ON u.id=h.user_id
         WHERE (SELECT count(*) FROM picked) <= $6 AND p.enabled AND $7=ANY(p.kinds)"
    ))
    .bind(server)
    .bind(who)
    .bind(channel)
    .bind(Permission::JoinVoice as i32)
    .bind(occasion == Occasion::Started)
    .bind(MAX_RECIPIENTS as i64)
    .bind(Kind::Voice)
    .fetch_all(&state.db)
    .await?;
    if targets.is_empty() {
        return Ok(());
    }
    // Whoever sits in a voice channel of this server has the app open, and
    // so has whoever has a page in front. Without Redis nobody counts: push
    // anyway.
    let mut users: Vec<Uuid> = targets.iter().map(|t| t.user_id).collect();
    users.sort_unstable();
    users.dedup();
    let mut busy = state.gateway.in_front(&users).await.unwrap_or_default();
    busy.extend(
        state
            .gateway
            .voice_snapshot(server)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|entry| entry.u),
    );
    // This push shows no picture.
    let shown = shown_person(state, Some(server), who, name, None).await?;
    let name = shown.name.as_str();
    // Where a tap leads, and the tag: the voice channel, as the pages' own
    // notice (`conversationPath`).
    let path = format!("/s/{server}/c/{channel}");
    let link = navigate(state, &path);
    let (link, path) = (link.as_str(), path.as_str());
    let message = Uuid::new_v4();
    let at = Utc::now();
    let (urgency, ttl) = match occasion {
        Occasion::Live => ("normal", LIVE_TTL.as_secs()),
        Occasion::Started => ("high", STARTED_COOLDOWN.as_secs()),
    };
    let results = futures_util::stream::iter(
        targets
            .into_iter()
            .filter(|target| !busy.contains(&target.user_id))
            .filter_map(|target| {
                let locale = target.locale;
                let (title, body) = match (target.hide_content, occasion) {
                    (true, Occasion::Live) => (i18n::is_live(locale, name), String::new()),
                    (true, Occasion::Started) => {
                        (i18n::in_a_voice_channel(locale, name), String::new())
                    }
                    (false, Occasion::Live) => (
                        format!("{name} · {server_name}"),
                        i18n::live_in(locale, name, voice.shown(locale)),
                    ),
                    (false, Occasion::Started) => (
                        format!("{name} · {server_name}"),
                        i18n::in_voice(locale, name, voice.shown(locale)),
                    ),
                };
                let payload = Payload {
                    title: &title,
                    body: &body,
                    path,
                    user: target.user_id,
                    channel,
                    message,
                    at,
                    recall: None,
                };
                match payload.encode(link, locale) {
                    Ok(raw) => Some((target, raw)),
                    Err(err) => {
                        warn!(error = %err, "push payload not encoded");
                        None
                    }
                }
            })
            .map(|(target, raw)| async move {
                (
                    send(push, &target, &raw, urgency, message, ttl).await,
                    target.endpoint,
                )
            }),
    )
    .buffer_unordered(8)
    .collect::<Vec<_>>()
    .await;
    let sent = settle(state, push, results).await.len();
    debug!(channel_id = %channel, ?occasion, sent, "voice push delivered");
    Ok(())
}

/// Where a ring leads.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// A voice channel of `server` (GEL-202).
    Voice { server: Uuid, channel: Uuid },
    /// The call of a DM or group (GEL-322).
    Conversation(Uuid),
}

impl Place {
    fn server(self) -> Option<Uuid> {
        match self {
            Self::Voice { server, .. } => Some(server),
            Self::Conversation(_) => None,
        }
    }

    fn channel(self) -> Uuid {
        match self {
            Self::Voice { channel, .. } | Self::Conversation(channel) => channel,
        }
    }

    /// As `conversationPath` in web/src/messages/notify.ts.
    fn path(self) -> String {
        match self {
            Self::Voice { server, channel } => format!("/s/{server}/c/{channel}"),
            Self::Conversation(channel) => format!("/d/{channel}"),
        }
    }

    /// How long a push service keeps the ring.
    fn ttl(self) -> Duration {
        match self {
            Self::Voice { .. } => ring::EVERY,
            Self::Conversation(_) => calls::RING,
        }
    }
}

/// What a ring's push names besides the caller.
enum Called {
    Voice(VoicePlace),
    /// A group's name; none for a DM or a group without one.
    Conversation(Option<String>),
}

impl Called {
    async fn load(state: &AppState, place: Place) -> Result<Option<Self>, ApiError> {
        Ok(match place {
            Place::Voice { server, channel } => sqlx::query_as(
                "SELECT c.name, c.starter_key, s.name AS server_name FROM channels c JOIN servers s ON s.id=c.server_id
                 WHERE c.id=$1 AND c.server_id=$2",
            )
            .bind(channel)
            .bind(server)
            .fetch_optional(&state.db)
            .await?
            .map(Self::Voice),
            Place::Conversation(channel) => {
                sqlx::query_scalar("SELECT NULLIF(name, '') FROM channels WHERE id=$1")
                    .bind(channel)
                    .fetch_optional(&state.db)
                    .await?
                    .map(Self::Conversation)
            }
        })
    }

    /// Title and body of the ring by `name`.
    fn texts(&self, locale: Locale, name: &str, hidden: bool) -> (String, String) {
        match (self, hidden) {
            (Self::Voice(_), true) => (i18n::rings_you_somewhere(locale, name), String::new()),
            (Self::Voice(place), false) => (
                format!("{name} · {}", place.server_name),
                i18n::rings_you(locale, name, place.voice.shown(locale)),
            ),
            (Self::Conversation(Some(group)), false) => {
                (i18n::calls_you(locale, name), group.clone())
            }
            (Self::Conversation(_), _) => (i18n::calls_you(locale, name), String::new()),
        }
    }
}

/// Rings `to` into the voice channel in the background, on the devices that
/// take voice pushes. `ring` is its id, for [`ring_over`], and its time. The
/// caller of this has checked that `to` wants to be disturbed there.
pub fn ring(
    state: &AppState,
    from: &Author,
    to: Uuid,
    server: Uuid,
    channel: Uuid,
    ring: (Uuid, DateTime<Utc>),
) {
    send_ring(state, from, to, Place::Voice { server, channel }, ring);
}

/// [`ring`] for a call in a DM or group (GEL-322).
pub fn call(state: &AppState, from: &Author, to: Uuid, channel: Uuid, ring: (Uuid, DateTime<Utc>)) {
    send_ring(state, from, to, Place::Conversation(channel), ring);
}

fn send_ring(state: &AppState, from: &Author, to: Uuid, place: Place, ring: (Uuid, DateTime<Utc>)) {
    let Some(push) = state.push.clone() else {
        return;
    };
    // Meant for one person, as a direct message: a burst of Lives does not
    // crowd it out.
    let Ok(slot) = push.dm_deliveries.clone().try_acquire_owned() else {
        state.metrics.rate_limited("push_dropped");
        return;
    };
    let (state, from) = (state.clone(), from.clone());
    tokio::spawn(async move {
        if let Err(err) = deliver_ring(&state, &push, &from, to, place, ring).await {
            debug!(error = err.code(), "ring push not sent");
        }
        drop(slot);
    });
}

async fn deliver_ring(
    state: &AppState,
    push: &Push,
    from: &Author,
    to: Uuid,
    place: Place,
    (ring, at): (Uuid, DateTime<Utc>),
) -> Result<(), ApiError> {
    let targets = own_targets(state, to, Some(Kind::Voice)).await?;
    if targets.is_empty() {
        return Ok(());
    }
    let Some(called) = Called::load(state, place).await? else {
        return Ok(());
    };
    let shown = shown_person(
        state,
        place.server(),
        from.id,
        &from.name,
        from.avatar_url.as_deref(),
    )
    .await?;
    let icon = shown.icon.as_deref();
    let name = shown.name.as_str();
    let channel = place.channel();
    // `RING_FRAGMENT` in web/src/messages/notify.ts: the page joins the
    // call, as long as the ring is open.
    let path = format!("{}#ring", place.path());
    let link = navigate(state, &path);
    let (link, path) = (link.as_str(), path.as_str());
    let results = futures_util::stream::iter(targets.into_iter().filter_map(|target| {
        let locale = target.locale;
        let (title, body) = called.texts(locale, name, target.hide_content);
        let payload = Payload {
            title: &title,
            body: &body,
            path,
            user: target.user_id,
            channel,
            message: ring,
            at,
            recall: None,
        };
        let extras = Extras {
            icon,
            ..Extras::default()
        };
        match payload.encode_with(link, locale, &extras) {
            Ok(raw) => Some((target, raw)),
            Err(err) => {
                warn!(error = %err, "push payload not encoded");
                None
            }
        }
    }))
    .map(|(target, raw)| async move {
        (
            send(push, &target, &raw, "high", ring, place.ttl().as_secs()).await,
            target.endpoint,
        )
    })
    .buffer_unordered(8)
    .collect::<Vec<_>>()
    .await;
    let sent = settle(state, push, results).await;
    if !sent.is_empty() {
        keep_receipts(state, push, ring, channel, &sent).await;
    }
    debug!(channel_id = %channel, sent = sent.len(), "ring push delivered");
    Ok(())
}

/// `user` answered `ring` with `session`: their other devices close its
/// notification, in the background. Not Apple's, as for a read elsewhere
/// ([`super::withdraw`]).
pub fn ring_over(
    state: &AppState,
    user: Uuid,
    session: &[u8],
    server: Uuid,
    channel: Uuid,
    ring: Uuid,
) {
    close_ring(state, user, session, Place::Voice { server, channel }, ring);
}

/// [`ring_over`] for a call in a DM or group (GEL-322), also when it ended
/// with nobody's answer; `session` is empty then.
pub fn call_over(state: &AppState, user: Uuid, session: &[u8], channel: Uuid, ring: Uuid) {
    close_ring(state, user, session, Place::Conversation(channel), ring);
}

fn close_ring(state: &AppState, user: Uuid, session: &[u8], place: Place, ring: Uuid) {
    let Some(push) = state.push.clone() else {
        return;
    };
    let (state, session) = (state.clone(), session.to_vec());
    let recalling = Recalling::start(&push.recalls);
    tokio::spawn(async move {
        let _recalling = recalling;
        let held: Result<Vec<Held>, sqlx::Error> = sqlx::query_as(
            "WITH taken AS (
                DELETE FROM push_receipts r USING push_subscriptions p
                WHERE r.message_id=$1 AND p.endpoint=r.endpoint AND p.user_id=$2
                  AND p.session_hash IS DISTINCT FROM $3 AND p.endpoint !~ $4
                RETURNING r.endpoint, r.message_id, r.sent_at
             )
             SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                    u.notifications_hide_content AS hide_content, u.locale,
                    t.message_id AS message, t.sent_at AS at
             FROM taken t
             JOIN push_subscriptions p ON p.endpoint=t.endpoint
             JOIN users u ON u.id=p.user_id",
        )
        .bind(ring)
        .bind(user)
        .bind(&session)
        .bind(APPLE_ENDPOINT)
        .fetch_all(&state.db)
        .await;
        let held = match held {
            Ok(held) if !held.is_empty() => held,
            Ok(_) => return,
            Err(err) => {
                debug!(error = %err, "ring not withdrawn");
                return;
            }
        };
        let (path, channel) = (place.path(), place.channel());
        let at = chrono::Utc::now();
        let sent = close_shown(&state, &push, held, &path, channel, ring, at).await;
        debug!(channel_id = %channel, sent, "ring withdrawn");
    });
}
