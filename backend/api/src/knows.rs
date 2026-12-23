//! What a client says it knows that the client before it did not.
//!
//! A v0.32 client sends `X-Gelabber-Knows: forums` on every `/api` request
//! and `knows=events,forums` on the `/ws` URL; the tokens are
//! comma-separated, so a later feature adds its own. A v0.31 client names
//! none. It shows no events and hears nothing about them (GEL-280), and must never
//! get a forum or a post (GEL-272): its desktop app cannot read a channel
//! kind it does not know and would lose the whole server, and its web app
//! would count the unread messages of a post it does not show. So without
//! the token every answer and frame leaves them out. remove in v0.33, once
//! every supported client knows both.

use std::convert::Infallible;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use uuid::Uuid;

use crate::error::ApiError;
use crate::state::AppState;

/// The request header that carries the tokens.
pub const HEADER: &str = "x-gelabber-knows";

/// The features a client named.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Knows {
    /// Forum channels and their posts: the `forum`, `media` and `post` channel kinds,
    /// their routes and gateway frames.
    pub forums: bool,
    /// Server events ([`crate::servers::events`]) and their `ev` frames.
    pub events: bool,
}

impl Knows {
    /// For what the server reads for itself.
    pub const ALL: Self = Self {
        forums: true,
        events: true,
    };

    /// The tokens of one header value or query parameter; unknown ones and
    /// blanks are ignored.
    pub fn parse(raw: &str) -> Self {
        let mut knows = Self::default();
        for token in raw.split(',').map(str::trim) {
            knows.forums |= token.eq_ignore_ascii_case("forums");
            knows.events |= token.eq_ignore_ascii_case("events");
        }
        knows
    }

    fn or(self, other: Self) -> Self {
        Self {
            forums: self.forums || other.forums,
            events: self.events || other.events,
        }
    }

    /// The tokens of a `/ws` query string (`knows=forums&…`).
    pub fn from_query(query: Option<&str>) -> Self {
        let mut knows = Self::default();
        for (name, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
            if name == "knows" {
                knows = knows.or(Self::parse(&value));
            }
        }
        knows
    }

    /// `404` unless the client knows forums: to one that does not, a forum
    /// does not exist.
    pub fn require_forums(self) -> Result<(), ApiError> {
        if self.forums {
            Ok(())
        } else {
            Err(ApiError::NotFound)
        }
    }
}

/// The channel of a request to `/api/channels/{id}` or a route below it.
fn channel_of(path: &str) -> Option<Uuid> {
    let rest = path.strip_prefix("/api/channels/")?;
    rest.split('/').next()?.parse().ok()
}

/// Answers `404` on every route of a channel that is a forum or a post to a
/// client that does not know them.
pub async fn hide_forums(
    State(state): State<AppState>,
    knows: Knows,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !knows.forums
        && let Some(channel) = channel_of(request.uri().path())
    {
        let hidden: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM channels WHERE id = $1 AND kind IN ('forum', 'media', 'post'))",
        )
        .bind(channel)
        .fetch_one(&state.db)
        .await?;
        if hidden {
            return Err(ApiError::NotFound);
        }
    }
    Ok(next.run(request).await)
}

impl<S: Send + Sync> FromRequestParts<S> for Knows {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let mut knows = Self::default();
        for value in parts.headers.get_all(HEADER) {
            if let Ok(raw) = value.to_str() {
                knows = knows.or(Self::parse(raw));
            }
        }
        Ok(knows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forums_is_one_token_among_others() {
        assert!(Knows::parse("forums").forums);
        assert!(Knows::parse(" polls , Forums ").forums);
        assert!(!Knows::parse("").forums);
        assert!(!Knows::parse("forumsx,forum").forums);
    }

    #[test]
    fn every_route_of_a_channel_names_it() {
        let id = Uuid::from_u128(7);
        assert_eq!(channel_of(&format!("/api/channels/{id}")), Some(id));
        assert_eq!(
            channel_of(&format!("/api/channels/{id}/messages/search")),
            Some(id)
        );
        assert_eq!(channel_of(&format!("/api/servers/{id}/channels")), None);
        assert_eq!(channel_of("/api/channels/positions"), None);
    }

    #[test]
    fn the_socket_says_it_in_its_query() {
        assert!(Knows::from_query(Some("caps=limit&knows=forums")).forums);
        assert!(Knows::from_query(Some("knows=other%2Cforums")).forums);
        assert!(!Knows::from_query(Some("caps=limit")).forums);
        assert!(!Knows::from_query(None).forums);
    }

    #[test]
    fn events_is_one_token_among_others() {
        assert!(Knows::from_query(Some("caps=limit&knows=events")).events);
        assert!(Knows::from_query(Some("knows=other%2Cevents")).events);
        assert!(!Knows::from_query(Some("knows=eventsx,event")).events);
        assert!(!Knows::from_query(Some("caps=limit")).events);
        assert!(!Knows::from_query(None).events);
        let both = Knows::from_query(Some("knows=events,forums"));
        assert!(both.events && both.forums);
    }
}
