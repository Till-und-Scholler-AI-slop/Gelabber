//! The push of new requests to join a server (GEL-146), to the people who
//! answer them, as the `jq` frame says it (`directory::requests` decides
//! when: the first at once, the ones after it counted). It names who asked,
//! never what they wrote.
//!
//! A server message's push (GEL-235): not where the server is muted or at
//! "nothing", not in Do not disturb, and not to someone who has a page of
//! the app in front. Its tag is the server's own id, so a later notice
//! replaces the earlier one and no message counts with it.
//!
//! And the push of a declined request to who asked ([`declined`], GEL-150), of
//! the kind for requests.

use futures_util::StreamExt;
use tracing::debug;
use uuid::Uuid;

use super::{
    Extras, Kind, MAX_RECIPIENTS, Payload, Push, TTL_SECS, Target, navigate, own_targets, send,
    settle,
};
use crate::{
    error::ApiError,
    gateway::protocol::{JoinDecline, JoinRequestNotice},
    i18n,
    state::AppState,
};

/// Pushes `news` of `server` to `to`, who answer its requests, in the
/// background.
pub fn announce(state: &AppState, server: Uuid, to: Vec<Uuid>, news: JoinRequestNotice) {
    let Some(push) = state.push.clone() else {
        return;
    };
    let Ok(slot) = push.channel_deliveries.clone().try_acquire_owned() else {
        state.metrics.rate_limited("push_dropped");
        return;
    };
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(err) = deliver(&state, &push, server, to, &news).await {
            debug!(error = err.code(), "join request push not sent");
        }
        drop(slot);
    });
}

async fn deliver(
    state: &AppState,
    push: &Push,
    server: Uuid,
    to: Vec<Uuid>,
    news: &JoinRequestNotice,
) -> Result<(), ApiError> {
    let busy = state.gateway.in_front(&to).await.unwrap_or_default();
    let to: Vec<Uuid> = to
        .into_iter()
        .filter(|user| !busy.contains(user))
        .take(MAX_RECIPIENTS)
        .collect();
    let targets: Vec<Target> = sqlx::query_as(concat!(
        "SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale
         FROM push_subscriptions p
         JOIN sessions s ON s.token_hash=p.session_hash AND s.expires_at>now()
         JOIN users u ON u.id=p.user_id
         JOIN servers sv ON sv.id=$2
         LEFT JOIN notification_settings ss ON ss.user_id=p.user_id
           AND ss.scope_kind='server' AND ss.scope_id=sv.id
         WHERE p.user_id=ANY($1) AND p.enabled AND $3=ANY(p.kinds)
           AND COALESCE(ss.level, sv.default_notify_level)<>'none'
           AND NOT (ss.muted IS TRUE AND (ss.muted_until IS NULL OR ss.muted_until>now()))
           AND NOT ",
        crate::dnd_active!()
    ))
    .bind(&to)
    .bind(server)
    .bind(Kind::Server)
    .fetch_all(&state.db)
    .await?;
    if targets.is_empty() {
        return Ok(());
    }
    let Some(server_name): Option<String> =
        sqlx::query_scalar("SELECT name FROM servers WHERE id=$1")
            .bind(server)
            .fetch_optional(&state.db)
            .await?
    else {
        return Ok(());
    };
    // `JOIN_REQUESTS_FRAGMENT` in web/src/messages/notify.ts.
    let path = format!("/s/{server}/settings#server-settings-beitrittsanfragen");
    let link = navigate(state, &path);
    let (link, path) = (link.as_str(), path.as_str());
    let message = Uuid::new_v4();
    let at = chrono::Utc::now();
    let icon = news.u.as_ref().and_then(|who| who.avatar_url.as_deref());
    let results = futures_util::stream::iter(targets.into_iter().filter_map(|target| {
        let locale = target.locale;
        let title = match &news.u {
            Some(who) => i18n::wants_to_join(locale, &who.name),
            None => i18n::new_join_requests(locale, news.n),
        };
        let payload = Payload {
            title: &title,
            body: if target.hide_content {
                ""
            } else {
                &server_name
            },
            path,
            user: target.user_id,
            channel: server,
            message,
            at,
            recall: None,
        };
        let extras = Extras {
            icon,
            ..Extras::default()
        };
        payload
            .encode_with(link, locale, &extras)
            .ok()
            .map(|raw| (target, raw))
    }))
    .map(|(target, raw)| async move {
        (
            send(push, &target, &raw, "normal", server, TTL_SECS).await,
            target.endpoint,
        )
    })
    .buffer_unordered(8)
    .collect::<Vec<_>>()
    .await;
    let sent = settle(state, push, results).await.len();
    debug!(server_id = %server, sent, "join request push delivered");
    Ok(())
}

/// The page of the account's own requests, `OWN_REQUESTS_PATH` in
/// web/src/messages/notify.ts.
const OWN_REQUESTS: &str = "/join-requests";

/// Pushes each decline to who asked, in the background.
pub fn declined(state: &AppState, notices: Vec<(Uuid, JoinDecline)>) {
    let Some(push) = state.push.clone().filter(|_| !notices.is_empty()) else {
        return;
    };
    let Ok(slot) = push.dm_deliveries.clone().try_acquire_owned() else {
        state.metrics.rate_limited("push_dropped");
        return;
    };
    let state = state.clone();
    tokio::spawn(async move {
        for (user, notice) in &notices {
            if let Err(err) = deliver_decline(&state, &push, *user, notice).await {
                debug!(error = err.code(), "decline push not sent");
            }
        }
        drop(slot);
    });
}

async fn deliver_decline(
    state: &AppState,
    push: &Push,
    to: Uuid,
    notice: &JoinDecline,
) -> Result<(), ApiError> {
    let link = navigate(state, OWN_REQUESTS);
    let message = Uuid::new_v4();
    let at = chrono::Utc::now();
    let mut results = Vec::new();
    for target in own_targets(state, to, Some(Kind::Request)).await? {
        let body = if target.hide_content {
            String::new()
        } else {
            i18n::join_request_retry(target.locale, &notice.n, notice.u)
        };
        let payload = Payload {
            title: i18n::join_request_declined(target.locale),
            body: &body,
            path: OWN_REQUESTS,
            user: target.user_id,
            channel: notice.s,
            message,
            at,
            recall: None,
        };
        if let Ok(raw) = payload.encode(&link, target.locale) {
            let sent = send(push, &target, &raw, "normal", message, TTL_SECS).await;
            results.push((sent, target.endpoint));
        }
    }
    settle(state, push, results).await;
    Ok(())
}
