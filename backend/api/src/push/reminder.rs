//! The push of a due reminder (GEL-120), as the `bm` frame says it
//! (`messages::bookmarks`). Like a reaction's push: not while a page of the
//! app is in front, not in do not disturb. An account that hides the content
//! of its notifications hears only that a reminder is due.
//!
//! The person asked for it, so neither the mute of its conversation nor the
//! kinds a device takes hold it back; a device with pushes off gets none.
//! Its tag is the notice's own id, so it neither replaces nor counts with
//! the notifications of the conversation.

use futures_util::StreamExt;
use tracing::debug;
use uuid::Uuid;

use super::{
    Extras, Payload, Push, TTL_SECS, heading, navigate, own_targets, send, settle, shown_person,
};
use crate::{error::ApiError, gateway::protocol::ReminderNotice, i18n, state::AppState};

/// Pushes `notice` to `to`, whose reminder it is, in the background.
pub fn announce(state: &AppState, to: Uuid, notice: ReminderNotice) {
    let Some(push) = state.push.clone() else {
        return;
    };
    let state = state.clone();
    let delivering = super::Recalling::start(&push.recalls);
    tokio::spawn(async move {
        let _delivering = delivering;
        // Waits for a free slot: nobody sends a dropped reminder again.
        let Ok(_slot) = push.dm_deliveries.clone().acquire_owned().await else {
            return;
        };
        if let Err(err) = deliver(&state, &push, to, &notice).await {
            debug!(error = err.code(), "reminder push not sent");
        }
    });
}

async fn deliver(
    state: &AppState,
    push: &Push,
    to: Uuid,
    notice: &ReminderNotice,
) -> Result<(), ApiError> {
    let targets = own_targets(state, to, None).await?;
    if targets.is_empty() {
        return Ok(());
    }
    let (_, conversation) = heading(state, notice.channel, notice.server).await?;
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
    let path = at_message(&conversation, notice.message);
    let link = navigate(state, &path);
    let link = link.as_str();
    let results = futures_util::stream::iter(targets.into_iter().filter_map(|target| {
        let locale = target.locale;
        let (title, body, icon) = if target.hide_content {
            (i18n::reminder_due(locale).to_owned(), "", None)
        } else {
            (
                i18n::reminder_of(locale, &from),
                notice.excerpt.as_str(),
                icon,
            )
        };
        let payload = Payload {
            title: &title,
            body,
            path: &path,
            user: target.user_id,
            channel: notice.id,
            message: notice.message,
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
            send(push, &target, &raw, "high", notice.id, TTL_SECS).await,
            target.endpoint,
        )
    })
    .buffer_unordered(8)
    .collect::<Vec<_>>()
    .await;
    let sent = settle(state, push, results).await.len();
    debug!(message_id = %notice.message, sent, "reminder push delivered");
    Ok(())
}

/// The conversation's path ([`heading`]) opened at `message`, as a message
/// link has it (`?m=`).
fn at_message(conversation: &str, message: Uuid) -> String {
    match conversation.split_once('#') {
        Some((page, fragment)) => format!("{page}?m={message}#{fragment}"),
        None => format!("{conversation}?m={message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_names_the_message_before_the_open_chat() {
        let id = Uuid::nil();
        assert_eq!(at_message("/d/1", id), format!("/d/1?m={id}"));
        assert_eq!(
            at_message("/s/1/c/2#chat", id),
            format!("/s/1/c/2?m={id}#chat")
        );
    }
}
