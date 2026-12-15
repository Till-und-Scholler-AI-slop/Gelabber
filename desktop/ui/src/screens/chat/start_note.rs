//! What a server channel's history start says under its first line
//! (GEL-103): whom a limited channel is for, and the next steps there.

use gelabber_client::{Channel, Permission, Role, ServerDetail};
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
    /// "Dieser Kanal ist für …".
    pub fn line(&self) -> String {
        match self {
            Self::Names(names) => texts::list_start_for(names),
            Self::OwnerOnly => texts::list_start_owner_only().to_owned(),
        }
    }
}

/// A button of the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartAction {
    /// "Kanal bearbeiten": the channel dialog the row menu opens.
    EditChannel,
    /// "Leute einladen": the invite dialog the server menu opens.
    Invite,
}

impl StartAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::EditChannel => texts::list_start_edit_channel(),
            Self::Invite => texts::list_start_invite(),
        }
    }
}

/// What the start of a server channel shows under its first line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartNote {
    /// `None` for an open channel.
    pub audience: Option<Audience>,
    pub actions: Vec<StartAction>,
}

impl StartNote {
    /// The start of `channel` for the signed-in user (`detail.server`) on a
    /// server of `version`, `empty` while it has no message: whom it is
    /// for when limited; "Kanal bearbeiten" for whoever manages channels;
    /// "Leute einladen" in an empty channel while the user is the server's
    /// only member and may invite.
    pub fn of(
        detail: &ServerDetail,
        channel: &Channel,
        empty: bool,
        version: Option<&str>,
    ) -> Self {
        let audience = List::See.of(channel).map(|held| {
            let names = access::names(&held, &detail.roles, &detail.members);
            if names.is_empty() {
                Audience::OwnerOnly
            } else {
                Audience::Names(names.join(", "))
            }
        });
        let me = &detail.server;
        let manages = me.role == Role::Owner
            || me.can(Permission::Administrator)
            || me.can(Permission::ManageChannels);
        let alone = detail.members.len() == 1;
        let actions = [
            (manages, StartAction::EditChannel),
            (
                empty && alone && me.may_invite(version),
                StartAction::Invite,
            ),
        ]
        .into_iter()
        .filter_map(|(shown, action)| shown.then_some(action))
        .collect();
        Self { audience, actions }
    }
}

/// Opens what `action` names for `channel` of `server`: the dialogs the
/// row menu's "Kanal bearbeiten" and the server menu's "Leute einladen"
/// open.
pub(super) fn run(
    ctx: &egui::Context,
    app: &AppCtx,
    server: Uuid,
    channel: Uuid,
    action: StartAction,
) {
    let found = app.client.with_state(|s| {
        let detail = s.detail(server)?;
        let ch = detail.channels.iter().find(|c| c.id == channel)?;
        Some((ch.clone(), detail.server.name.clone()))
    });
    let Some((ch, name)) = found else {
        return;
    };
    match action {
        StartAction::EditChannel => dialogs::open_channel(ctx, server, Some(&ch), ch.category_id),
        StartAction::Invite => dialogs::open_invite(ctx, server, &name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testkit::{HOME, LENA, SPIELE, workspace};

    const V19: Option<&str> = Some("0.19.0");

    /// Wohnzimmer as Lena, its owner and only member, sees it.
    fn wohnzimmer() -> ServerDetail {
        serde_json::from_value(workspace("GET", &format!("/servers/{HOME}")).unwrap().body).unwrap()
    }

    fn channel(detail: &ServerDetail, name: &str) -> Channel {
        detail
            .channels
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .clone()
    }

    /// Lena as a member who holds `flags`, beside Kai.
    fn as_member(mut detail: ServerDetail, flags: &[Permission]) -> ServerDetail {
        detail.server.role = Role::Member;
        detail.server.owner_id = Uuid::from_u128(0x4a);
        detail.server.permissions = flags.to_vec();
        detail.members[0].role = Role::Member;
        let mut kai = detail.members[0].clone();
        kai.user_id = Uuid::from_u128(0x4a);
        kai.role = Role::Owner;
        detail.members.push(kai);
        detail
    }

    #[test]
    fn a_limited_channel_says_whom_it_is_for() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let d = wohnzimmer();
        let spiele = channel(&d, "spiele");
        assert_eq!(spiele.id.to_string(), SPIELE);
        let audience = StartNote::of(&d, &spiele, false, V19).audience.unwrap();
        assert_eq!(
            audience.line(),
            "Dieser Kanal ist für Moderation, Stammgäste."
        );
        // Single members follow the roles.
        let mut with_lena = spiele.clone();
        with_lena.member_ids = vec![LENA.parse().unwrap()];
        assert_eq!(
            StartNote::of(&d, &with_lena, false, V19).audience,
            Some(Audience::Names("Moderation, Stammgäste, Lena".into()))
        );
        // Nobody left: the owner's.
        let mut owner_only = spiele.clone();
        owner_only.role_ids.clear();
        let audience = StartNote::of(&d, &owner_only, false, V19).audience.unwrap();
        assert_eq!(audience, Audience::OwnerOnly);
        assert_eq!(audience.line(), "Dieser Kanal ist nur für den Inhaber.");
        // A deleted role is not named; none left reads the same.
        let mut gone = d.clone();
        gone.roles.clear();
        assert_eq!(
            StartNote::of(&gone, &spiele, false, V19).audience,
            Some(Audience::OwnerOnly)
        );
        // An open channel says nothing.
        assert_eq!(
            StartNote::of(&d, &channel(&d, "allgemein"), false, V19).audience,
            None
        );
    }

    #[test]
    fn edit_is_offered_to_who_manages_channels() {
        let d = wohnzimmer();
        let allgemein = channel(&d, "allgemein");
        let edit = |d: &ServerDetail| {
            StartNote::of(d, &allgemein, false, V19)
                .actions
                .contains(&StartAction::EditChannel)
        };
        assert!(edit(&d), "the owner");
        assert!(edit(&as_member(d.clone(), &[Permission::ManageChannels])));
        assert!(edit(&as_member(d.clone(), &[Permission::Administrator])));
        assert!(!edit(&as_member(d.clone(), &[Permission::ManageServer])));
    }

    #[test]
    fn invite_is_offered_in_an_empty_channel_of_a_server_of_one() {
        let d = wohnzimmer();
        let allgemein = channel(&d, "allgemein");
        let invite = |d: &ServerDetail, empty, version| {
            StartNote::of(d, &allgemein, empty, version)
                .actions
                .contains(&StartAction::Invite)
        };
        assert!(invite(&d, true, V19));
        assert_eq!(
            StartNote::of(&d, &allgemein, true, V19).actions,
            [StartAction::EditChannel, StartAction::Invite]
        );
        assert!(!invite(&d, false, V19), "a message was written");
        let mut two = d.clone();
        two.members.push(two.members[0].clone());
        two.members[1].user_id = Uuid::from_u128(0x4b);
        assert!(!invite(&two, true, V19), "someone else is here");
        // Without `create_invites`; a v0.18 server lets everyone invite.
        let mut shy = d.clone();
        shy.server
            .permissions
            .retain(|p| *p != Permission::CreateInvites);
        assert!(!invite(&shy, true, V19));
        assert!(invite(&shy, true, Some("0.18.4")));
    }
}
