//! What a client says it knows that the client before it did not (GEL-311).
//!
//! A v0.28 client sends `X-Gelabber-Knows: groups` on every `/api` request
//! and `knows=groups` on the `/ws` URL; the tokens are comma-separated, so
//! a later feature adds its own. A v0.27 client sends neither and must never
//! get a group: its desktop app cannot read a channel kind it does not
//! know and would lose its whole DM list, and its web app would count the
//! unread messages of a conversation it does not show. So without the
//! token every answer and frame leaves groups out. remove in v0.29, once
//! every supported client knows groups.

use std::convert::Infallible;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use crate::error::ApiError;

/// The request header that carries the tokens.
pub const HEADER: &str = "x-gelabber-knows";

/// The features a client named.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Knows {
    /// Group conversations: the `group` channel kind, its routes, list
    /// items and gateway frame.
    pub groups: bool,
}

impl Knows {
    /// The tokens of one header value or query parameter; unknown ones and
    /// blanks are ignored.
    pub fn parse(raw: &str) -> Self {
        let mut knows = Self::default();
        for token in raw.split(',').map(str::trim) {
            if token.eq_ignore_ascii_case("groups") {
                knows.groups = true;
            }
        }
        knows
    }

    /// The tokens of a `/ws` query string (`knows=groups&…`).
    pub fn from_query(query: Option<&str>) -> Self {
        let mut knows = Self::default();
        for (name, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
            if name == "knows" {
                knows.groups |= Self::parse(&value).groups;
            }
        }
        knows
    }

    /// `404` unless the client knows groups: to one that does not, a group
    /// does not exist.
    pub fn require_groups(self) -> Result<(), ApiError> {
        if self.groups {
            Ok(())
        } else {
            Err(ApiError::NotFound)
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Knows {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let mut knows = Self::default();
        for value in parts.headers.get_all(HEADER) {
            if let Ok(raw) = value.to_str() {
                knows.groups |= Self::parse(raw).groups;
            }
        }
        Ok(knows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_is_one_token_among_others() {
        assert!(Knows::parse("groups").groups);
        assert!(Knows::parse(" polls , Groups ").groups);
        assert!(!Knows::parse("").groups);
        assert!(!Knows::parse("groupsx,group").groups);
    }

    #[test]
    fn the_socket_says_it_in_its_query() {
        assert!(Knows::from_query(Some("caps=limit&knows=groups")).groups);
        assert!(Knows::from_query(Some("knows=other%2Cgroups")).groups);
        assert!(!Knows::from_query(Some("caps=limit")).groups);
        assert!(!Knows::from_query(None).groups);
    }
}
