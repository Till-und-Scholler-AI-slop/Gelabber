//! Preview the server as a role (GEL-110): the server as a member holding
//! only "Alle Mitglieder" and the chosen roles would see it. Client only,
//! no request acts as another member: one pure lens over the signed-in
//! user's own server detail, which [`crate::store::State::detail`] applies
//! while a preview of that server runs.

use uuid::Uuid;

use crate::models::{Permission, Role, ServerDetail};

/// A running preview, held in memory only: [`crate::store::State::preview`].
/// It ends with "Beenden", on sign-out or a change of account, and when
/// its server or one of its roles is gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub server: Uuid,
    /// The custom roles the synthetic member holds; empty: "Alle
    /// Mitglieder" alone.
    pub roles: Vec<Uuid>,
    /// [`preview_detail`] of the server's detail, made afresh after every
    /// write of the state.
    pub(crate) shown: ServerDetail,
}

/// The flags that only open management tools. A preview leaves them out,
/// so nothing in it can change the server: it shows the member's view,
/// not the role's tools.
const MANAGEMENT: [Permission; 6] = [
    Permission::ManageServer,
    Permission::ManageChannels,
    Permission::ManageMessages,
    Permission::PinMessages,
    Permission::ModerateMembers,
    Permission::CreateInvites,
];

/// The detail the API would send a member holding only "Alle Mitglieder"
/// and `roles` (`backend/api/src/servers/mod.rs` `visible_to`,
/// `servers/membership.rs`): that member's flags without [`MANAGEMENT`]
/// (`administrator` stays, the talk rule reads it), only the channels and
/// categories they see, and `me`'s own row holding `roles` as a member, so
/// [`ServerDetail::talks_in`] answers for them. A channel opened to single
/// members never admits them: they are nobody in particular. Roles the
/// server does not have are left out.
pub fn preview_detail(detail: &ServerDetail, roles: &[Uuid], me: Uuid) -> ServerDetail {
    let roles: Vec<Uuid> = roles
        .iter()
        .copied()
        .filter(|id| detail.role(*id).is_some())
        .collect();
    let holds = |p: &Permission| {
        detail.server.member_permissions.contains(p)
            || roles
                .iter()
                .filter_map(|id| detail.role(*id))
                .any(|r| r.permissions.contains(p))
    };
    let administrator = holds(&Permission::Administrator);
    let views = administrator || holds(&Permission::ViewChannels);
    let admitted = |limited: bool, ids: &[Uuid]| {
        administrator || !limited || ids.iter().any(|id| roles.contains(id))
    };

    let mut shown = detail.clone();
    shown.server.role = Role::Member;
    shown.server.permissions = Permission::ALL
        .into_iter()
        .filter(|p| administrator || holds(p))
        .filter(|p| !MANAGEMENT.contains(p))
        .collect();
    let (channels, hidden): (Vec<_>, Vec<_>) = detail
        .channels
        .iter()
        .cloned()
        .partition(|c| views && admitted(c.limited, &c.role_ids));
    shown.categories.retain(|category| {
        let holds = |list: &[crate::models::Channel]| {
            list.iter().any(|c| c.category_id == Some(category.id))
        };
        holds(&channels)
            || (!holds(&hidden) && views && admitted(category.limited, &category.role_ids))
    });
    shown.channels = channels;
    if let Some(own) = shown.members.iter_mut().find(|m| m.user_id == me) {
        own.role = Role::Member;
        own.role_ids = roles;
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Talk;
    use serde_json::json;

    const ME: u128 = 1;
    const OWNER: u128 = 2;
    const MODS: u128 = 10;
    const ADMINS: u128 = 11;
    const GUESTS: u128 = 12;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn channel(n: u128, category: u128, limited: &[u128], send: &[u128]) -> serde_json::Value {
        json!({
            "id": id(n), "server_id": id(100), "category_id": (category > 0).then(|| id(category)),
            "name": format!("c{n}"), "kind": "text", "created_at": "2026-01-01T00:00:00Z",
            "limited": !limited.is_empty(), "role_ids": limited.iter().map(|r| id(*r)).collect::<Vec<_>>(),
            "member_ids": [], "send_limited": !send.is_empty(),
            "send_role_ids": send.iter().map(|r| id(*r)).collect::<Vec<_>>()
        })
    }

    fn category(n: u128, limited: &[u128]) -> serde_json::Value {
        json!({
            "id": id(n), "server_id": id(100), "name": format!("k{n}"),
            "created_at": "2026-01-01T00:00:00Z", "limited": !limited.is_empty(),
            "role_ids": limited.iter().map(|r| id(*r)).collect::<Vec<_>>()
        })
    }

    fn role(n: u128, flags: &[&str], position: i32) -> serde_json::Value {
        json!({
            "id": id(n), "server_id": id(100), "name": format!("r{n}"), "color": "blue",
            "permissions": flags, "position": position, "created_at": "2026-01-01T00:00:00Z"
        })
    }

    /// The owner's server: "Alle Mitglieder" sees and writes; Mods manage
    /// messages and members, Admins hold `administrator`, Guests nothing.
    /// Category 50 holds open c1 and c2 limited to Mods; 51 holds only
    /// c3, limited to Admins; 52 is empty and limited to Mods; 53 is empty
    /// and open. c4, with no category, is opened to me alone; c5 lets
    /// only Mods write.
    fn server() -> ServerDetail {
        let mut channels = vec![
            channel(1, 50, &[], &[]),
            channel(2, 50, &[MODS], &[]),
            channel(3, 51, &[ADMINS], &[]),
            channel(4, 0, &[GUESTS], &[]),
            channel(5, 0, &[], &[MODS]),
        ];
        channels[3]["member_ids"] = json!([id(ME)]);
        serde_json::from_value(json!({
            "id": id(100), "name": "Wohnzimmer", "owner_id": id(OWNER), "icon_url": null,
            "created_at": "2026-01-01T00:00:00Z", "role": "member",
            "permissions": Permission::ALL, "blocked": false,
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "member_permissions": ["view_channels", "send_messages", "create_invites"],
            "categories": [category(50, &[]), category(51, &[]), category(52, &[MODS]), category(53, &[])],
            "channels": channels,
            "members": [
                {"user_id": id(ME), "name": "Lena", "username": "lena", "deactivated": false, "bot": false,
                 "avatar_url": null,
                 "joined_at": "2026-01-01T00:00:00Z", "status_text": null, "accent_color": null,
                 "avatar_decoration": null, "role": "member", "role_ids": [id(ADMINS)]},
                {"user_id": id(OWNER), "name": "Kai", "username": "kai", "deactivated": false, "bot": false,
                 "avatar_url": null,
                 "joined_at": "2026-01-01T00:00:00Z", "status_text": null, "accent_color": null,
                 "avatar_decoration": null, "role": "owner", "role_ids": []}
            ],
            "roles": [
                role(ADMINS, &["administrator"], 0),
                role(MODS, &["manage_messages", "moderate_members", "mention_everyone"], 1),
                role(GUESTS, &[], 2)
            ], "emoji": []
        }))
        .expect("server detail")
    }

    fn channels(d: &ServerDetail) -> Vec<String> {
        d.channels.iter().map(|c| c.name().to_owned()).collect()
    }

    fn categories(d: &ServerDetail) -> Vec<String> {
        d.categories.iter().map(|c| c.name().to_owned()).collect()
    }

    /// "Alle Mitglieder" alone sees the open channels only: not the one
    /// limited to a role, nor the one opened to the signed-in user, who
    /// is not the member previewed.
    #[test]
    fn a_limited_channel_stays_hidden_without_its_role() {
        let base = preview_detail(&server(), &[], id(ME));
        assert_eq!(channels(&base), ["c1", "c5"]);
        let mods = preview_detail(&server(), &[id(MODS)], id(ME));
        assert_eq!(channels(&mods), ["c1", "c2", "c5"]);
        let guests = preview_detail(&server(), &[id(GUESTS)], id(ME));
        assert_eq!(channels(&guests), ["c1", "c4", "c5"]);
    }

    /// The backend's rule: a category shows with a visible channel in it,
    /// or, holding no hidden channel, when its own list admits the member.
    #[test]
    fn categories_follow_the_servers_rule() {
        let base = preview_detail(&server(), &[], id(ME));
        // 51 holds only a hidden channel; 52 is empty but for Mods.
        assert_eq!(categories(&base), ["k50", "k53"]);
        let mods = preview_detail(&server(), &[id(MODS)], id(ME));
        assert_eq!(categories(&mods), ["k50", "k52", "k53"]);
    }

    /// Without `view_channels` nothing shows, not even an open channel or
    /// category.
    #[test]
    fn without_view_channels_nothing_shows() {
        let mut detail = server();
        detail
            .server
            .member_permissions
            .retain(|p| *p != Permission::ViewChannels);
        let base = preview_detail(&detail, &[], id(ME));
        assert!(base.channels.is_empty());
        assert!(base.categories.is_empty());
        assert!(!base.server.can(Permission::ViewChannels));
    }

    /// `administrator` sees every channel and category and holds every
    /// member flag, the talk rule's included, but no management tool.
    #[test]
    fn an_administrator_role_sees_everything_without_the_tools() {
        let admins = preview_detail(&server(), &[id(ADMINS)], id(ME));
        assert_eq!(channels(&admins), ["c1", "c2", "c3", "c4", "c5"]);
        assert_eq!(categories(&admins), ["k50", "k51", "k52", "k53"]);
        assert!(admins.server.can(Permission::Administrator));
        assert!(admins.server.can(Permission::Speak));
        assert_eq!(admins.talks_in(id(5), id(ME)), Talk::Yes);
        for flag in MANAGEMENT {
            assert!(!admins.server.can(flag), "{flag:?}");
        }
    }

    /// The own row holds exactly the previewed roles, as a member, so the
    /// existing talk rule answers for the preview; the other rows stay.
    #[test]
    fn the_own_row_holds_the_previewed_roles() {
        let base = preview_detail(&server(), &[], id(ME));
        let own = base.members.iter().find(|m| m.user_id == id(ME)).unwrap();
        assert!(own.role_ids.is_empty());
        assert_eq!(own.role, Role::Member);
        assert_eq!(base.talks_in(id(5), id(ME)), Talk::Only(vec!["r10".into()]));
        let mods = preview_detail(&server(), &[id(MODS)], id(ME));
        let own = mods.members.iter().find(|m| m.user_id == id(ME)).unwrap();
        assert_eq!(own.role_ids, [id(MODS)]);
        assert_eq!(mods.talks_in(id(5), id(ME)), Talk::Yes);
        let kai = mods
            .members
            .iter()
            .find(|m| m.user_id == id(OWNER))
            .unwrap();
        assert_eq!(kai.role, Role::Owner);
        // A role the server does not have is nobody's.
        let gone = preview_detail(&server(), &[id(99)], id(ME));
        assert_eq!(channels(&gone), ["c1", "c5"]);
    }

    /// The flags are "Alle Mitglieder"'s and the roles', in canonical
    /// order, without the management ones: Mods keep `mention_everyone`
    /// and lose `manage_messages` and `moderate_members`, everyone loses
    /// `create_invites`, and the server reads as a member's.
    #[test]
    fn management_flags_are_left_out() {
        let mods = preview_detail(&server(), &[id(MODS)], id(ME));
        assert_eq!(
            mods.server.permissions,
            [
                Permission::ViewChannels,
                Permission::MentionEveryone,
                Permission::SendMessages
            ]
        );
        assert_eq!(mods.server.role, Role::Member);
        let base = preview_detail(&server(), &[], id(ME));
        assert_eq!(
            base.server.permissions,
            [Permission::ViewChannels, Permission::SendMessages]
        );
    }

    /// The state lenses only the previewed server, keeps the API's detail
    /// for the call, and ends the preview when its role, its server or
    /// the account is gone.
    #[test]
    fn the_state_lenses_its_server_until_the_role_or_server_goes() {
        use crate::store::{Session, State};

        let signed_in = || {
            let mut s = State::default();
            let me = json!({
                "id": id(ME), "email": "lena@example.test", "name": "Lena", "username": "lena", "username_chosen": true,
                "avatar_url": null,
                "created_at": "2026-01-01T00:00:00Z", "bio": null, "pronouns": null,
                "status_text": null, "accent_color": null, "banner_color": null,
                "banner_url": null, "avatar_decoration": null, "locale": "de", "time_format": "auto"
            });
            s.session = Session::Authenticated(Box::new(serde_json::from_value(me).unwrap()));
            let mut other = server();
            other.server.id = id(200);
            s.server_details.insert(id(100), server());
            s.server_details.insert(id(200), other);
            s
        };
        let mut s = signed_in();
        s.start_preview(id(100), vec![id(MODS)]);
        assert!(s.previewing(id(100)) && !s.previewing(id(200)));
        assert_eq!(channels(s.detail(id(100)).unwrap()), ["c1", "c2", "c5"]);
        assert!(!s.server(id(100)).unwrap().can(Permission::ManageMessages));
        assert_eq!(s.raw_detail(id(100)).unwrap().channels.len(), 5);
        assert_eq!(s.detail(id(200)).unwrap().channels.len(), 5);

        // A new channel for Mods shows once the state is written.
        let mut added: crate::models::Channel =
            serde_json::from_value(channel(6, 0, &[MODS], &[])).unwrap();
        added.stored_name = "c6".into();
        s.server_details
            .get_mut(&id(100))
            .unwrap()
            .channels
            .push(added);
        s.relens();
        assert_eq!(
            channels(s.detail(id(100)).unwrap()),
            ["c1", "c2", "c5", "c6"]
        );

        s.server_details
            .get_mut(&id(100))
            .unwrap()
            .roles
            .retain(|r| r.id != id(MODS));
        s.relens();
        assert!(s.preview().is_none());
        assert_eq!(s.detail(id(100)).unwrap().channels.len(), 6);

        let mut s = signed_in();
        s.start_preview(id(100), vec![]);
        s.forget_server(id(100));
        s.relens();
        assert!(s.preview().is_none());

        let mut s = signed_in();
        s.start_preview(id(100), vec![]);
        s.reset_account();
        assert!(s.preview().is_none());
    }
}
