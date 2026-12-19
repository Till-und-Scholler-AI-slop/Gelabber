//! `/api/channels/{id}/links`: the links shared in a channel or DM, the
//! newest message first (GEL-148). A message counts as the search's
//! `has=link` counts it (GEL-141), so the list shows what the caller reads
//! in the history and nothing else.

use std::collections::HashMap;

use axum::Router;
use axum::extract::{Query, State};
use axum::response::Json;
use axum::routing::get;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Author, Message, messaging_channel, search, validate};
use crate::attachments::shared::PAGE;
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::limits;
use crate::path::Id;
use crate::previews::urls;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/api/channels/{id}/links", get(list))
}

#[derive(Deserialize)]
struct Params {
    before: Option<String>,
}

#[derive(Serialize)]
struct SharedLinks {
    links: Vec<SharedLink>,
    /// Where the next page starts, while there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<String>,
}

/// One address of one message.
#[derive(Serialize)]
struct SharedLink {
    url: String,
    /// The title of the message's preview of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// The message hides the address in `||…||`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    spoiler: bool,
    message_id: Uuid,
    author: Author,
    created_at: DateTime<Utc>,
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Query(params): Query<Params>,
) -> Result<Json<SharedLinks>, ApiError> {
    limits::shared_page(&state, user.id)?;
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let mut fields = FieldErrors::new();
    let before = validate::cursor(params.before.as_deref(), "before", &mut fields);
    validate::finish(fields)?;
    let reader = access.reader(user.id);
    let page = search::with_link(&state.db, channel_id, reader, before, PAGE as i64).await?;
    let mut messages = page.messages.into_iter().rev();
    let mut links = Vec::new();
    let mut last = None;
    while links.len() < PAGE
        && let Some(message) = messages.next()
    {
        last = Some(validate::bound(message.created_at, message.id));
        links.extend(of(message));
    }
    let more = page.has_more || messages.next().is_some();
    Ok(Json(SharedLinks {
        links,
        before: last.filter(|_| more),
    }))
}

fn of(message: Message) -> impl Iterator<Item = SharedLink> {
    let mut titles: HashMap<String, String> = message
        .previews
        .into_iter()
        .filter_map(|preview| Some((preview.url, preview.title?)))
        .collect();
    urls::addresses(&message.content)
        .into_iter()
        .map(move |link| {
            let url = String::from(link.url);
            SharedLink {
                title: titles.remove(&url),
                url,
                spoiler: link.spoiler,
                message_id: message.id,
                author: message.author.clone(),
                created_at: message.created_at,
            }
        })
}
