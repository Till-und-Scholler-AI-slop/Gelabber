//! The push of a reaction notice (GEL-231): the author of a message hears
//! that someone reacted to it, as the `rx` frame says it
//! (`messages::reactions` decides whether). Like an operator message's push:
//! not while a page of the app is in front, not in do not disturb, and
//! without the text for an account that hides it.
//!
//! Its tag is the message's own (`data.channel` is the message's id), so it
//! neither replaces nor counts with the notifications of the conversation,
//! and a later notice about the same message replaces the earlier one, on
//! screen and, by the same `Topic`, at a push service still holding it. The
//! author never got the message's own push under that topic, and the notice
//! leaves no receipt, so a recall of the message does not touch it.

use futures_util::StreamExt;
use tracing::debug;
use uuid::Uuid;

use super::{
    Extras, Kind, Payload, Push, TTL_SECS, heading, navigate, own_targets, send, settle,
    shown_person,
};
use crate::{error::ApiError, gateway::protocol::ReactionNotice, i18n, state::AppState};

/// Pushes `notice` to `to`, its message's author, in the background.
pub fn announce(state: &AppState, to: Uuid, notice: ReactionNotice) {
    let Some(push) = state.push.clone() else {
        return;
    };
    let Ok(slot) = push.dm_deliveries.clone().try_acquire_owned() else {
        state.metrics.rate_limited("push_dropped");
        return;
    };
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(err) = deliver(&state, &push, to, &notice).await {
            debug!(error = err.code(), "reaction push not sent");
        }
        drop(slot);
    });
}

async fn deliver(
    state: &AppState,
    push: &Push,
    to: Uuid,
    notice: &ReactionNotice,
) -> Result<(), ApiError> {
    // A reaction in a server is a server message's, in a DM a direct
    // message's (GEL-235).
    let kind = if notice.server.is_some() {
        Kind::Server
    } else {
        Kind::Dm
    };
    let targets = own_targets(state, to, Some(kind)).await?;
    if targets.is_empty() {
        return Ok(());
    }
    let (_, path) = heading(state, notice.channel, notice.server).await?;
    let shown = shown_person(
        state,
        notice.server,
        notice.from.id,
        &notice.from.name,
        notice.from.avatar_url.as_deref(),
    )
    .await?;
    let icon = shown.icon.as_deref();
    let from = shown.name;
    let link = navigate(state, &path);
    let link = link.as_str();
    // Each notice is a notification of its own: the worker shows a newer
    // one in place of the one before under the same tag.
    let id = Uuid::new_v4();
    let results = futures_util::stream::iter(targets.into_iter().filter_map(|target| {
        let locale = target.locale;
        let title = i18n::reacted(locale, &from, &notice.emoji, notice.others);
        let body = if target.hide_content {
            ""
        } else {
            notice.excerpt.as_str()
        };
        let payload = Payload {
            title: &title,
            body,
            path: &path,
            user: target.user_id,
            channel: notice.message,
            message: id,
            at: notice.at,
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
            send(push, &target, &raw, "normal", notice.message, TTL_SECS).await,
            target.endpoint,
        )
    })
    .buffer_unordered(8)
    .collect::<Vec<_>>()
    .await;
    let sent = settle(state, push, results).await.len();
    debug!(message_id = %notice.message, sent, "reaction push delivered");
    Ok(())
}
