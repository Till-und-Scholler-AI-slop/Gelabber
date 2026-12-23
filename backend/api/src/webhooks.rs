//! `POST /api/webhooks/{id}/{token}` (GEL-337): how another service posts a
//! message to a text channel. `servers::webhooks` creates the addresses;
//! `docs/native/webhook-api.md` says what services can rely on.
//!
//! The route lives outside the CSRF layer, alone, and reads no cookie: whoever
//! has the token may post, and a page elsewhere cannot make a browser add it.
//! Every request counts against its client address before anything is looked
//! up, and every message against its webhook. The token stays out of the log
//! ([`logged_path`]).

use std::borrow::Cow;

use axum::Router;
use axum::body::{self, Body};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Json;
use axum::routing::post;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use subtle::ConstantTimeEq;
use tracing::info;
use uuid::Uuid;

use crate::auth::oidc::routes::Peer;
use crate::auth::validate as account;
use crate::error::{ApiError, FieldErrors};
use crate::limits::{self, WEBHOOK_PER_MIN, WEBHOOK_REQUESTS_PER_MIN};
use crate::messages::validate::{self, CONTENT_MAX};
use crate::messages::webhook::{self, Sender};
use crate::state::AppState;
use crate::token;

const PREFIX: &str = "/api/webhooks/";

/// Longest `username`, in characters.
pub const USERNAME_MAX: usize = 32;

/// Largest body: [`CONTENT_MAX`] characters, each escaped as a pair of
/// `\uXXXX`, are 24 kB, and services send fields this route ignores.
const BODY_MAX: usize = 64 * 1024;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/webhooks/{id}/{token}", post(receive))
}

/// `path` as the request log shows it: without the token of an address.
pub fn logged_path(path: &str) -> Cow<'_, str> {
    match path
        .strip_prefix(PREFIX)
        .and_then(|rest| rest.split_once('/'))
    {
        Some((id, _)) => Cow::Owned(format!("{PREFIX}{id}/…")),
        None => Cow::Borrowed(path),
    }
}

/// What a service posts. Other fields are ignored: many services send the
/// ones Discord knows.
#[derive(Debug, Deserialize)]
struct Post {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    username: Option<String>,
}

#[derive(Debug, Serialize)]
struct Posted {
    /// The message.
    id: Uuid,
}

async fn receive(
    State(state): State<AppState>,
    Path((id, raw)): Path<(String, String)>,
    headers: HeaderMap,
    Peer(peer): Peer,
    body: Body,
) -> Result<(StatusCode, Json<Posted>), ApiError> {
    let ip = limits::client_ip(&headers, peer);
    limits::shared_hit(&state, "webhook_ip", &ip, WEBHOOK_REQUESTS_PER_MIN).await?;
    let id: Uuid = id.parse().map_err(|_| ApiError::NotFound)?;
    let sent = accept(&state, id, &raw, &headers, body).await;
    let status = match &sent {
        Ok(_) => StatusCode::CREATED,
        Err(err) => err.status(),
    };
    info!(webhook_id = %id, status = status.as_u16(), "webhook called");
    sent.map(|posted| (status, Json(posted)))
}

async fn accept(
    state: &AppState,
    id: Uuid,
    raw: &str,
    headers: &HeaderMap,
    body: Body,
) -> Result<Posted, ApiError> {
    let webhook = find(state, id, raw).await?;
    let body = body::to_bytes(body, BODY_MAX)
        .await
        .map_err(|_| ApiError::TooLarge(format!("The body is over {BODY_MAX} bytes.").into()))?;
    let (content, username) = parse(&body)?;
    limits::shared_hit(state, "webhook", &id.to_string(), WEBHOOK_PER_MIN).await?;
    let sender = Sender {
        id,
        token_hash: &webhook.token_hash,
        server: webhook.server_id,
        channel: webhook.channel_id,
        allow_mentions: webhook.allow_mentions,
    };
    match webhook::write(state, &sender, username.as_deref(), &content, headers).await {
        Ok(message) => Ok(Posted { id: message.id }),
        Err(err @ ApiError::TooManyMentions { .. }) => Err(ApiError::InvalidPost(err.message())),
        Err(err) => Err(err),
    }
}

#[derive(FromRow)]
struct Found {
    token_hash: Vec<u8>,
    server_id: Uuid,
    channel_id: Uuid,
    allow_mentions: bool,
    blocked: bool,
}

/// The webhook of an address, `404` when there is none, deleted or never
/// made, or its token is another.
async fn find(state: &AppState, id: Uuid, raw: &str) -> Result<Found, ApiError> {
    if !token::is_valid(raw) {
        return Err(ApiError::NotFound);
    }
    let found: Found = sqlx::query_as(
        "SELECT w.token_hash, s.id AS server_id, w.channel_id, w.allow_mentions, \
                s.blocked_at IS NOT NULL AS blocked \
         FROM webhooks w JOIN channels c ON c.id = w.channel_id \
         JOIN servers s ON s.id = c.server_id WHERE w.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    if !bool::from(found.token_hash.ct_eq(&token::hash(raw))) {
        return Err(ApiError::NotFound);
    }
    if found.blocked {
        return Err(ApiError::ServerBlocked);
    }
    Ok(found)
}

/// The text and the name of a posted body, by the rules of a message and an
/// account's name, with an error that tells the service's author what is
/// wrong.
fn parse(body: &[u8]) -> Result<(String, Option<String>), ApiError> {
    let invalid = |message: &'static str| ApiError::InvalidPost(message.into());
    // Read as an object first: serde would take the array `["text"]` too.
    let post = serde_json::from_slice(body)
        .and_then(|object| Post::deserialize(Value::Object(object)))
        .map_err(|_| {
        invalid("The body must be a JSON object with the text \"content\" and, if wanted, the text \"username\".")
    })?;
    let mut errors = FieldErrors::new();
    let content = validate::content_optional(post.content.as_deref().unwrap_or(""), &mut errors);
    let content = match (content, errors.get("content").copied()) {
        (Some(content), _) if !content.is_empty() => content,
        (_, Some("too_long")) => {
            return Err(ApiError::TooLarge(
                format!("\"content\" can have up to {CONTENT_MAX} characters.").into(),
            ));
        }
        (_, Some(_)) => return Err(invalid("\"content\" has control characters.")),
        _ => return Err(invalid("\"content\" is missing or empty.")),
    };
    let username = match post.username {
        None => None,
        Some(raw) => Some(
            account::display_name(&raw, None, &mut errors)
                .filter(|name| name.chars().count() <= USERNAME_MAX)
                .ok_or_else(|| invalid("\"username\" must be a name of 1 to 32 characters."))?,
        ),
    };
    Ok((content, username))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_never_shows_a_token() {
        let id = Uuid::new_v4();
        let raw = token::generate();
        for path in [
            format!("/api/webhooks/{id}/{raw}"),
            format!("/api/webhooks/{id}/{raw}/slack"),
            format!("/api/webhooks/x/{raw}"),
        ] {
            assert!(!logged_path(&path).contains(&raw), "{path}");
        }
        assert_eq!(logged_path("/api/servers/x/bots"), "/api/servers/x/bots");
    }

    #[test]
    fn a_body_is_a_message_or_says_what_is_wrong() {
        let ok = |body: &str| parse(body.as_bytes()).unwrap();
        assert_eq!(ok(r#"{"content":" **ok** "}"#), ("**ok**".into(), None));
        assert_eq!(
            ok(r#"{"content":"x","username":" CI ","embeds":[{}],"avatar_url":"http://x"}"#),
            ("x".into(), Some("CI".into()))
        );
        assert_eq!(ok(r#"{"content":"x","username":null}"#).1, None);
        let name = "n".repeat(USERNAME_MAX + 1);
        for body in [
            "".to_owned(),
            "content=x".to_owned(),
            r#"["x"]"#.to_owned(),
            r#"{"content":5}"#.to_owned(),
            "{}".to_owned(),
            r#"{"content":"  "}"#.to_owned(),
            r#"{"content":"a\u0007"}"#.to_owned(),
            r#"{"content":"x","username":""}"#.to_owned(),
            r#"{"content":"x","username":"Hilfe (Operator)"}"#.to_owned(),
            format!(r#"{{"content":"x","username":"{name}"}}"#),
        ] {
            let err = parse(body.as_bytes()).unwrap_err();
            assert_eq!(err.status(), StatusCode::BAD_REQUEST, "{body}");
        }
        let long = format!(r#"{{"content":"{}"}}"#, "x".repeat(CONTENT_MAX + 1));
        assert_eq!(
            parse(long.as_bytes()).unwrap_err().status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
}
