//! Which server tag the account wears after its name (GEL-98). Saving it,
//! on any device, and a change of the tag by its server arrive as the
//! account's own profile frame `pf`, which reads the choice again. A v0.28
//! server, and one whose directory is off, has no `/api/me/server-tag`
//! (404): then the choice stays unknown and the interface offers none (for
//! v0.28, remove in v0.30).

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::models::ServerTag;
use crate::{ApiError, Client, Http};

/// A tag the account may wear, with the server it belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTagChoice {
    #[serde(flatten)]
    pub tag: ServerTag,
    pub name: String,
    #[serde(default)]
    pub icon_url: Option<String>,
}

/// `GET` and `PUT /api/me/server-tag`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTagChoices {
    /// Whose tag the account chose. Not among `tags` while that server's
    /// tag does not show: then nobody sees it.
    pub server_id: Option<Uuid>,
    pub tags: Vec<ServerTagChoice>,
}

impl ServerTagChoices {
    /// The tag others see after the account's name.
    pub fn worn(&self) -> Option<&ServerTag> {
        let server = self.server_id?;
        self.tags
            .iter()
            .map(|choice| &choice.tag)
            .find(|tag| tag.server_id == server)
    }
}

/// Op key of [`Client::set_server_tag`].
pub const SET_SERVER_TAG: &str = "set_server_tag";

impl Http {
    /// `None` from a server without the choice (404).
    pub async fn server_tags(&self) -> Result<Option<ServerTagChoices>, ApiError> {
        match self.get("/me/server-tag").await {
            Ok(choices) => Ok(Some(choices)),
            Err(error) if error.status() == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Wears `server`'s tag, or none.
    pub async fn set_server_tag(&self, server: Option<Uuid>) -> Result<ServerTagChoices, ApiError> {
        self.send(Method::PUT, "/me/server-tag", &json!({"server_id": server}))
            .await
    }
}

impl Client {
    /// `GET /api/me/server-tag`, at sign-in, on the account's own profile
    /// frame and whenever the choice opens. Op key `load_server_tags`.
    pub fn load_server_tags(&self) {
        let http = self.http().clone();
        self.run(
            "load_server_tags",
            async move { http.server_tags().await },
            |s, choices| s.server_tags = choices,
        );
    }

    /// Saves the choice; op [`SET_SERVER_TAG`]. After a failure, such as a
    /// tag that went away meanwhile, the choices are read again.
    pub fn set_server_tag(&self, server: Option<Uuid>) {
        let http = self.http().clone();
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            match this
                .op_in(epoch, SET_SERVER_TAG, http.set_server_tag(server))
                .await
            {
                Some(saved) => {
                    this.write_in(epoch, |s| s.server_tags = Some(saved));
                }
                None => this.load_server_tags(),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_tag_is_worn_only_while_its_server_shows_it() {
        let (film, book) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let choices = |server: Option<Uuid>| -> ServerTagChoices {
            serde_json::from_value(json!({"server_id": server, "tags": [
                {"server_id": film, "name": "Filmclub", "icon_url": null, "text": "FILM", "emoji": "🎬"},
            ]}))
            .unwrap()
        };
        assert_eq!(
            choices(Some(film)).worn(),
            Some(&ServerTag {
                server_id: film,
                text: "FILM".into(),
                emoji: Some("🎬".into()),
            })
        );
        assert_eq!(choices(Some(book)).worn(), None);
        assert_eq!(choices(None).worn(), None);
    }
}
