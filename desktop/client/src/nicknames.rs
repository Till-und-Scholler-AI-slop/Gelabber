//! Nicknames only the account sees (GEL-313): one per friend, kept when
//! the friendship ends until removed. A change on any of the account's
//! devices arrives as the account frame `nn`, which reads the list again.
//! A v0.27 server has no `/api/me/nicknames` (404): then nobody has one and
//! the interface offers none (remove in v0.29).
//!
//! Also how someone is shown inside a server ([`State::shown`]): by the
//! nickname (GEL-91) and the picture (GEL-94) they have there.

use std::collections::HashMap;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::{Author, Member, ServerProfile};
use crate::store::{Notice, OpState, State};
use crate::{ApiError, Client, Http, Lenient};

/// The longest nickname, in characters (`user_nicknames_length`).
pub const NICKNAME_MAX: usize = 32;

/// The longest nickname in a server, in characters (GEL-91), as an
/// account's name.
pub const SERVER_NICKNAME_MAX: usize = 64;

/// One of `GET /api/me/nicknames`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nickname {
    pub user_id: Uuid,
    pub nickname: String,
}

/// The nickname as the server keeps it: trimmed, 1 to [`NICKNAME_MAX`]
/// characters, no control characters; `None` when it would turn it down.
pub fn nickname_input(raw: &str) -> Option<&str> {
    let value = raw.trim();
    let count = value.chars().count();
    ((1..=NICKNAME_MAX).contains(&count) && !value.chars().any(char::is_control)).then_some(value)
}

impl State {
    /// The account's nickname for `user`.
    pub fn nickname(&self, user: Uuid) -> Option<&str> {
        self.nicknames.as_ref()?.get(&user).map(String::as_str)
    }

    /// The name the interface shows for `user`, whose account name (or
    /// "Gelöschtes Konto") is `name`: the account's nickname wins. Only for
    /// what the account itself reads, never for what goes out to others.
    pub fn display_name<'a>(&'a self, user: Uuid, name: &'a str) -> &'a str {
        self.nickname(user).unwrap_or(name)
    }

    /// The server keeps nicknames (a v0.27 server does not; remove in
    /// v0.29).
    pub fn nicknames_supported(&self) -> bool {
        self.nicknames.is_some()
    }

    /// `user` as shown in `server`, or outside servers with `None`; `name`
    /// and `avatar_url` are the account's as the caller holds them (a
    /// message's author, a voice seat). In a server whose member list has
    /// them, as [`Self::shown_member`]; someone who left shows as the caller
    /// holds them.
    pub fn shown<'a>(
        &'a self,
        server: Option<Uuid>,
        user: Uuid,
        name: &'a str,
        avatar_url: Option<&'a str>,
    ) -> Shown<'a> {
        let member = server
            .and_then(|server| self.server_details.get(&server))
            .and_then(|detail| detail.members.iter().find(|m| m.user_id == user));
        self.person(user, member, name, avatar_url)
    }

    /// `author` of something in `channel`, as [`Self::shown`] where it is.
    pub fn shown_author<'a>(&'a self, channel: Uuid, author: &'a Author) -> Shown<'a> {
        self.shown(
            self.channel(channel).and_then(|c| c.server_id),
            author.id,
            author.shown_name(),
            author.avatar_url.as_deref(),
        )
    }

    /// A member as shown in their server: the viewer's nickname for them
    /// (GEL-313), else their nickname there (GEL-91), else the account's
    /// name; their picture there (GEL-94), else the account's.
    pub fn shown_member<'a>(&'a self, member: &'a Member) -> Shown<'a> {
        self.person(
            member.user_id,
            Some(member),
            &member.name,
            member.avatar_url.as_deref(),
        )
    }

    fn person<'a>(
        &'a self,
        user: Uuid,
        member: Option<&'a Member>,
        name: &'a str,
        avatar_url: Option<&'a str>,
    ) -> Shown<'a> {
        let nickname = member.and_then(|m| m.nickname.as_deref());
        Shown {
            name: self.display_name(user, nickname.unwrap_or(name)),
            avatar_url: member
                .and_then(|m| m.server_avatar_url.as_deref())
                .or(avatar_url),
        }
    }

    fn member_mut(&mut self, server: Uuid, user: Uuid) -> Option<&mut Member> {
        let detail = self.server_details.get_mut(&server)?;
        detail.members.iter_mut().find(|m| m.user_id == user)
    }

    /// `user`'s nickname in `server` as the server last said it (GEL-91).
    pub fn set_server_nickname(&mut self, server: Uuid, user: Uuid, nickname: Option<String>) {
        if let Some(member) = self.member_mut(server, user) {
            member.nickname = nickname;
        }
    }

    /// `user`'s nickname and picture in `server` (GEL-94), as the server
    /// last said them.
    pub(crate) fn set_server_look(
        &mut self,
        server: Uuid,
        user: Uuid,
        nickname: Option<String>,
        avatar_url: Option<String>,
    ) {
        if let Some(member) = self.member_mut(server, user) {
            member.nickname = nickname;
            member.server_avatar_url = avatar_url;
        }
    }

    /// `user`'s whole profile in `server` as a write of it answered
    /// (GEL-94).
    pub(crate) fn keep_server_profile(&mut self, server: Uuid, user: Uuid, kept: ServerProfile) {
        self.set_server_look(server, user, kept.nickname.clone(), kept.avatar_url.clone());
        if let Some(card) = self.profiles.get_mut(&(user, Some(server))) {
            card.server_profile = Some(kept);
        }
    }
}

/// Someone as the interface shows them: the name and the picture.
/// Initials without a picture still come from the account's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown<'a> {
    pub name: &'a str,
    pub avatar_url: Option<&'a str>,
}

impl Http {
    /// `None` from a server without nicknames (404, v0.27; remove in v0.29).
    pub async fn nicknames(&self) -> Result<Option<Vec<Nickname>>, ApiError> {
        match self.get("/me/nicknames").await {
            Ok(Lenient(list)) => Ok(Some(list)),
            Err(error) if error.status() == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Upserts; only for a friend.
    pub async fn set_nickname(&self, user: Uuid, nickname: &str) -> Result<(), ApiError> {
        let body = serde_json::json!({ "nickname": nickname });
        self.send(Method::PUT, &format!("/users/{user}/nickname"), &body)
            .await
    }

    /// Idempotent.
    pub async fn remove_nickname(&self, user: Uuid) -> Result<(), ApiError> {
        self.send_empty(Method::DELETE, &format!("/users/{user}/nickname"))
            .await
    }
}

impl Client {
    /// `GET /api/me/nicknames`, at sign-in and on the frame `nn`. Op key
    /// `nicknames`.
    pub fn load_nicknames(&self) {
        let http = self.http().clone();
        self.run(
            "nicknames",
            async move { http.nicknames().await },
            |s, list| {
                s.nicknames = list.map(|list| {
                    list.into_iter()
                        .map(|n| (n.user_id, n.nickname))
                        .collect::<HashMap<_, _>>()
                });
            },
        );
    }

    /// Gives `user` the nickname `nickname` (checked with
    /// [`nickname_input`]). Op key `nickname:{user}`; the list is read
    /// again either way.
    pub fn set_nickname(&self, user: Uuid, nickname: &str) {
        let (http, nickname) = (self.http().clone(), nickname.to_owned());
        self.nickname_op(
            user,
            async move { http.set_nickname(user, &nickname).await },
        );
    }

    /// Takes the nickname of `user` away. Op key `nickname:{user}`.
    pub fn remove_nickname(&self, user: Uuid) {
        let http = self.http().clone();
        self.nickname_op(user, async move { http.remove_nickname(user).await });
    }

    fn nickname_op(
        &self,
        user: Uuid,
        work: impl Future<Output = Result<(), ApiError>> + Send + 'static,
    ) {
        let this = self.clone();
        self.spawn(async move {
            let key = format!("nickname:{user}");
            if this.op(&key, work).await.is_none()
                && let Some(OpState::Failed(error)) = this.with_state(|s| s.op(&key).cloned())
            {
                this.notify(Notice::Failed {
                    failed: gelabber_i18n::friends::nickname_failed(),
                    gone: None,
                    error,
                });
            }
            this.load_nicknames();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nickname_is_trimmed_and_held_to_the_servers_rules() {
        assert_eq!(nickname_input("  Lenchen "), Some("Lenchen"));
        assert_eq!(nickname_input("   "), None);
        assert_eq!(
            nickname_input(&"ä".repeat(32)),
            Some("ä".repeat(32).as_str())
        );
        assert_eq!(nickname_input(&"ä".repeat(33)), None);
        assert_eq!(nickname_input("Len\u{7}a"), None);
    }

    #[test]
    fn the_nickname_wins_over_the_account_name() {
        let lena = Uuid::from_u128(1);
        let mut s = State::default();
        assert_eq!(s.display_name(lena, "Lena"), "Lena");
        assert!(!s.nicknames_supported());
        s.nicknames = Some(HashMap::from([(lena, "Lenchen".to_owned())]));
        assert_eq!(s.display_name(lena, "Lena"), "Lenchen");
        assert_eq!(s.display_name(Uuid::from_u128(2), "Tom"), "Tom");
    }
}
