//! What a client says it knows that the client before it did not (GEL-280).
//!
//! A v0.32 client opens its gateway socket as `/ws?knows=events`; the tokens
//! are comma-separated, so a later feature adds its own. A v0.31 client names
//! none, shows no events and hears nothing about them. remove in v0.33, once
//! every supported client knows events.

/// The features a client named.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Knows {
    /// Server events ([`crate::servers::events`]) and their `ev` frames.
    pub events: bool,
}

impl Knows {
    /// The tokens of a `/ws` query string (`knows=events&…`); unknown ones
    /// are ignored.
    pub fn from_query(query: Option<&str>) -> Self {
        let mut knows = Self::default();
        for (name, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
            if name == "knows" {
                knows.events |= value.split(',').any(|token| token.trim() == "events");
            }
        }
        knows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_is_one_token_among_others() {
        assert!(Knows::from_query(Some("caps=limit&knows=events")).events);
        assert!(Knows::from_query(Some("knows=other%2Cevents")).events);
        assert!(!Knows::from_query(Some("knows=eventsx,event")).events);
        assert!(!Knows::from_query(Some("caps=limit")).events);
        assert!(!Knows::from_query(None).events);
    }
}
