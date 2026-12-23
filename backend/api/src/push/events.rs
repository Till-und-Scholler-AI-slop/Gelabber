//! The push of an event's start, of a moved start and of a cancelled event
//! (GEL-280), as the `ev` frame says it, to those going
//! ([`crate::servers::events`] decides who is not disturbed). A server's
//! push (GEL-235): on the devices that take those, and not while a page of
//! the app is in front. An account that hides the content of its
//! notifications hears only that something happened to an event.
//!
//! A tap on a start opens the voice channel, where the join button is; on
//! the other two the server's overview, which knows the reader's time zone.
//! Its tag is the notice's own id, the one a page shows it under.

use std::collections::HashMap;

use futures_util::StreamExt;
use tracing::debug;
use uuid::Uuid;

use super::{Kind, Payload, Push, TTL_SECS, Target, navigate, send, settle};
use crate::{
    error::ApiError,
    gateway::protocol::{EventNews, EventNotice},
    i18n,
    state::AppState,
};

/// Pushes each notice to its person, in the background.
pub fn announce(state: &AppState, notices: Vec<(Uuid, EventNotice)>) {
    let Some(push) = state.push.clone().filter(|_| !notices.is_empty()) else {
        return;
    };
    let state = state.clone();
    let delivering = super::Recalling::start(&push.recalls);
    tokio::spawn(async move {
        let _delivering = delivering;
        // Waits for a free slot: nobody sends a dropped one again.
        let Ok(_slot) = push.server_deliveries.clone().acquire_owned().await else {
            return;
        };
        if let Err(err) = deliver(&state, &push, notices.into_iter().collect()).await {
            debug!(error = err.code(), "event push not sent");
        }
    });
}

async fn deliver(
    state: &AppState,
    push: &Push,
    notices: HashMap<Uuid, EventNotice>,
) -> Result<(), ApiError> {
    let users: Vec<Uuid> = notices.keys().copied().collect();
    let busy = state.gateway.in_front(&users).await.unwrap_or_default();
    let targets: Vec<Target> = sqlx::query_as(
        "SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale
         FROM push_subscriptions p
         JOIN sessions s ON s.token_hash=p.session_hash AND s.expires_at>now()
         JOIN users u ON u.id=p.user_id
         WHERE p.user_id=ANY($1) AND p.enabled AND $2=ANY(p.kinds)",
    )
    .bind(&users)
    .bind(Kind::Server)
    .fetch_all(&state.db)
    .await?;
    let results = futures_util::stream::iter(
        targets
            .into_iter()
            .filter(|target| !busy.contains(&target.user_id))
            .filter_map(|target| {
                let notice = notices.get(&target.user_id)?;
                let raw = payload(state, &target, notice)?;
                Some((target, raw, notice.k, notice.id))
            }),
    )
    .map(|(target, raw, news, id)| async move {
        // A start wakes a sleeping phone: the others are waiting.
        let urgency = match news {
            EventNews::Started => "high",
            EventNews::Moved | EventNews::Cancelled => "normal",
        };
        (
            send(push, &target, &raw, urgency, id, TTL_SECS).await,
            target.endpoint,
        )
    })
    .buffer_unordered(8)
    .collect::<Vec<_>>()
    .await;
    let sent = settle(state, push, results).await.len();
    debug!(sent, "event push delivered");
    Ok(())
}

fn payload(state: &AppState, target: &Target, notice: &EventNotice) -> Option<Vec<u8>> {
    let locale = target.locale;
    let (title, body) = if target.hide_content {
        (i18n::some_event(locale, notice.k).to_owned(), String::new())
    } else {
        (
            i18n::event_news(locale, notice.k, &notice.title),
            i18n::event_news_place(locale, notice.k, &notice.voice, &notice.server_name),
        )
    };
    let path = match notice.k {
        EventNews::Started => format!("/s/{}/c/{}", notice.server, notice.channel),
        EventNews::Moved | EventNews::Cancelled => format!("/s/{}", notice.server),
    };
    Payload {
        title: &title,
        body: &body,
        path: &path,
        user: target.user_id,
        channel: notice.id,
        message: notice.id,
        at: notice.at,
        recall: None,
    }
    .encode(&navigate(state, &path), locale)
    .ok()
}
