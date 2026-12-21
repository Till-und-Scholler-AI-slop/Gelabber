//! Who may send the account message and friend requests (GEL-320) and who
//! sees its whole profile card (GEL-102): settings the account keeps. A
//! change on any of the account's devices arrives as the account frame `pv`,
//! which reads them again. A v0.27 server has no `/api/privacy` (404): then
//! the settings stay unknown and the interface offers none (remove in
//! v0.29).

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::{ApiError, Client, Http};

/// Who may send the account a friend request, from open to closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FriendRequestsFrom {
    #[default]
    Everyone,
    /// Members of a shared server, and anyone with the friend code.
    Servers,
    /// Only with the friend code.
    Code,
    None,
}

impl FriendRequestsFrom {
    pub const ALL: [Self; 4] = [Self::Everyone, Self::Servers, Self::Code, Self::None];
}

/// `GET /api/privacy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Privacy {
    /// Members of shared servers may send the account message requests.
    pub message_requests: bool,
    pub friend_requests: FriendRequestsFrom,
    /// Only friends see the whole profile card. `None` from a v0.28 server,
    /// which shows it to everyone (remove in v0.30).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_friends_only: Option<bool>,
}

/// `PUT /api/privacy`: a field it does not name stays as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PrivacyPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_requests: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friend_requests: Option<FriendRequestsFrom>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_friends_only: Option<bool>,
}

impl Privacy {
    fn with(self, patch: PrivacyPatch) -> Self {
        Self {
            message_requests: patch.message_requests.unwrap_or(self.message_requests),
            friend_requests: patch.friend_requests.unwrap_or(self.friend_requests),
            card_friends_only: patch.card_friends_only.or(self.card_friends_only),
        }
    }

    /// `before`'s value of each field `patch` set, unless a newer value
    /// replaced it meanwhile.
    fn undo(self, patch: PrivacyPatch, before: Self) -> Self {
        Self {
            message_requests: match patch.message_requests {
                Some(set) if set == self.message_requests => before.message_requests,
                _ => self.message_requests,
            },
            friend_requests: match patch.friend_requests {
                Some(set) if set == self.friend_requests => before.friend_requests,
                _ => self.friend_requests,
            },
            card_friends_only: match patch.card_friends_only {
                Some(set) if Some(set) == self.card_friends_only => before.card_friends_only,
                _ => self.card_friends_only,
            },
        }
    }
}

/// Op key of [`Client::set_privacy`].
pub const SET_PRIVACY: &str = "set_privacy";

impl Http {
    /// `None` from a server without the settings (404, v0.27; remove in
    /// v0.29).
    pub async fn privacy(&self) -> Result<Option<Privacy>, ApiError> {
        match self.get("/privacy").await {
            Ok(privacy) => Ok(Some(privacy)),
            Err(error) if error.status() == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Answers the settings as the server keeps them.
    pub async fn set_privacy(&self, patch: PrivacyPatch) -> Result<Privacy, ApiError> {
        self.send(Method::PUT, "/privacy", &patch).await
    }
}

impl Client {
    /// `GET /api/privacy`, at sign-in and on the frame `pv`. Op key
    /// `load_privacy`.
    pub fn load_privacy(&self) {
        let http = self.http().clone();
        self.run(
            "load_privacy",
            async move { http.privacy().await },
            |s, privacy| s.privacy = privacy,
        );
    }

    /// Saves `patch`, shown at once; on failure the earlier values come
    /// back and op [`SET_PRIVACY`] says so. Nothing while the settings are
    /// unknown.
    pub fn set_privacy(&self, patch: PrivacyPatch) {
        let Some(before) = self.write(|s| {
            let before = s.privacy?;
            s.privacy = Some(before.with(patch));
            Some(before)
        }) else {
            return;
        };
        let http = self.http().clone();
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            match this
                .op_in(epoch, SET_PRIVACY, http.set_privacy(patch))
                .await
            {
                Some(saved) => this.write_in(epoch, |s| s.privacy = Some(saved)),
                None => this.write_in(epoch, |s| {
                    s.privacy = s.privacy.map(|now| now.undo(patch, before));
                }),
            };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_read_and_write_as_the_server_has_them() {
        let privacy: Privacy =
            serde_json::from_str(r#"{"message_requests": false, "friend_requests": "code"}"#)
                .unwrap();
        assert_eq!(
            privacy,
            Privacy {
                message_requests: false,
                friend_requests: FriendRequestsFrom::Code,
                card_friends_only: None,
            }
        );
        let patch = PrivacyPatch {
            friend_requests: Some(FriendRequestsFrom::None),
            ..PrivacyPatch::default()
        };
        assert_eq!(
            serde_json::to_value(patch).unwrap(),
            serde_json::json!({"friend_requests": "none"})
        );
    }

    #[test]
    fn a_failed_save_gives_back_only_what_it_changed() {
        let before = Privacy {
            message_requests: true,
            friend_requests: FriendRequestsFrom::Everyone,
            card_friends_only: Some(true),
        };
        let patch = PrivacyPatch {
            message_requests: Some(false),
            card_friends_only: Some(false),
            ..PrivacyPatch::default()
        };
        let shown = before.with(patch);
        assert!(!shown.message_requests);
        assert_eq!(shown.card_friends_only, Some(false));
        assert_eq!(shown.undo(patch, before), before);
        // A newer value replaced it meanwhile: it stays.
        let newer = Privacy {
            message_requests: true,
            friend_requests: FriendRequestsFrom::Servers,
            card_friends_only: Some(true),
        };
        assert_eq!(newer.undo(patch, before), newer);
    }
}
