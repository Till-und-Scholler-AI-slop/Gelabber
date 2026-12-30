//! What a server channel's history start says under its first line
//! (GEL-103): whom a limited channel is for, and an empty one's next step.

use gelabber_client::{Channel, ServerDetail};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::shell::access::{self, List};
use crate::screens::shell::dialogs;

/// Whom a limited channel is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Its roles by position, then its single members, as "Zugriff" names
    /// them.
    Names(String),
    /// Neither left: the owner's and the administrators' alone.
    OwnerOnly,
}

impl Audience {
    /// "Nur für …".
    pub fn line(&self) -> String {
        match self {
            Self::Names(names) => texts::list_start_for(names),
            Self::OwnerOnly => texts::list_start_owner_only().to_owned(),
        }
    }
}

/// What the start of a server channel shows under its first line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartNote {
    /// `None` for an open channel.
    pub audience: Option<Audience>,
    /// "Leute einladen".
    pub invite: bool,
}

impl StartNote {
    /// The start of `channel` for the signed-in user (`detail.server`),
    /// `empty` while it has no message: whom it is
    /// for when limited; "Leute einladen" in an empty channel while the user is the server's
    /// only member and may invite.
    pub fn of(detail: &ServerDetail, channel: &Channel, empty: bool) -> Self {
        let audience = List::See.of(channel).map(|held| {
            let names = access::names(&held, &detail.roles, &detail.members);
            if names.is_empty() {
                Audience::OwnerOnly
            } else {
                Audience::Names(names.join(", "))
            }
        });
        let me = &detail.server;
        let alone = detail.people() == 1;
        let invite = empty && alone && me.may_invite();
        Self { audience, invite }
    }
}

/// Opens the invite dialog of `server`, as its menu does.
pub(super) fn invite(ctx: &egui::Context, app: &AppCtx, server: Uuid) {
    let name = |s: &gelabber_client::State| s.detail(server).map(|d| d.server.name.clone());
    if let Some(name) = app.client.with_state(name) {
        dialogs::open_invite(ctx, server, &name);
    }
}

#[cfg(test)]
mod tests {
    use gelabber_client::Permission;

    use super::*;
    use crate::app::testkit::{HOME, LENA, SPIELE, workspace};

    /// Wohnzimmer as Lena, its owner and only member, sees it.
    fn wohnzimmer() -> ServerDetail {
        serde_json::from_value(workspace("GET", &format!("/servers/{HOME}")).unwrap().body).unwrap()
    }

    fn channel(detail: &ServerDetail, name: &str) -> Channel {
        detail
            .channels
            .iter()
            .find(|c| c.name() == name)
            .unwrap()
            .clone()
    }

    #[test]
    fn a_limited_channel_says_whom_it_is_for() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let d = wohnzimmer();
        let spiele = channel(&d, "spiele");
        assert_eq!(spiele.id.to_string(), SPIELE);
        let audience = StartNote::of(&d, &spiele, false).audience.unwrap();
        assert_eq!(audience.line(), "Nur für Moderation, Stammgäste.");
        // Single members follow the roles.
        let mut with_lena = spiele.clone();
        with_lena.member_ids = vec![LENA.parse().unwrap()];
        assert_eq!(
            StartNote::of(&d, &with_lena, false).audience,
            Some(Audience::Names("Moderation, Stammgäste, Lena".into()))
        );
        // Nobody left: the owner's.
        let mut owner_only = spiele.clone();
        owner_only.role_ids.clear();
        let audience = StartNote::of(&d, &owner_only, false).audience.unwrap();
        assert_eq!(audience, Audience::OwnerOnly);
        assert_eq!(audience.line(), "Nur für den Inhaber.");
        // A deleted role is not named; none left reads the same.
        let mut gone = d.clone();
        gone.roles.clear();
        assert_eq!(
            StartNote::of(&gone, &spiele, false).audience,
            Some(Audience::OwnerOnly)
        );
        // An open channel says nothing.
        assert_eq!(
            StartNote::of(&d, &channel(&d, "allgemein"), false).audience,
            None
        );
    }

    #[test]
    fn invite_is_offered_in_an_empty_channel_of_a_server_of_one() {
        let d = wohnzimmer();
        let allgemein = channel(&d, "allgemein");
        let invite = |d: &ServerDetail, empty| StartNote::of(d, &allgemein, empty).invite;
        assert!(invite(&d, true));
        assert!(!invite(&d, false), "a message was written");
        let mut two = d.clone();
        two.members.push(two.members[0].clone());
        two.members[1].user_id = Uuid::from_u128(0x4b);
        assert!(!invite(&two, true), "someone else is here");
        // Without `create_invites`.
        let mut shy = d.clone();
        shy.server
            .permissions
            .retain(|p| *p != Permission::CreateInvites);
        assert!(!invite(&shy, true));
    }
}
