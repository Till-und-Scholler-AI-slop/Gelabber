//! The role hierarchy (GEL-317; web servers/roles.ts, the API's
//! `servers/rank.rs`): who ranks above whom, what a member may grant, and
//! which moves of the role order they may make. Pure functions over a
//! server's detail, so the editor can ask them of a state it has not sent
//! yet.

use std::cmp::Ordering;

use uuid::Uuid;

use crate::models::{Member, Permission, Role, ServerDetail, ServerRole};

/// Where a member stands. The greater rank is the higher one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rank {
    /// Holds no custom role that counts: below every custom role.
    Base,
    /// The smallest `position` among the custom roles held, without those
    /// members pick for themselves (GEL-163).
    Role(i32),
    /// The server's owner: above everything.
    Owner,
}

impl Ord for Rank {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Owner, Self::Owner) | (Self::Base, Self::Base) => Ordering::Equal,
            (Self::Owner, _) | (Self::Role(_), Self::Base) => Ordering::Greater,
            (_, Self::Owner) | (Self::Base, Self::Role(_)) => Ordering::Less,
            // A lower position ranks higher.
            (Self::Role(a), Self::Role(b)) => b.cmp(a),
        }
    }
}

impl PartialOrd for Rank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A step in the role order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

fn is_owner(user: Uuid, server: &ServerDetail) -> bool {
    server.server.owner_id == user
        || server
            .members
            .iter()
            .any(|m| m.user_id == user && m.role == Role::Owner)
}

/// The custom roles `user` holds that the server still has.
fn held(user: Uuid, server: &ServerDetail) -> impl Iterator<Item = &ServerRole> {
    server
        .members
        .iter()
        .filter(move |m| m.user_id == user)
        .flat_map(|m| m.role_ids.iter())
        .filter_map(|id| server.role(*id))
}

/// The member's custom roles the server still has, `keep`ing some, the
/// highest of them.
fn highest<'a>(
    member: &Member,
    server: &'a ServerDetail,
    keep: impl Fn(&ServerRole) -> bool,
) -> Option<&'a ServerRole> {
    member
        .role_ids
        .iter()
        .filter_map(|id| server.role(*id))
        .filter(|r| keep(r))
        .min_by_key(|r| (r.position, r.id))
}

/// The role whose colour the member's name takes (GEL-321, web
/// `topRole`): their highest custom role that has a colour (GEL-323).
pub fn color_role<'a>(member: &Member, server: &'a ServerDetail) -> Option<&'a ServerRole> {
    highest(member, server, |r| r.color.hex().is_some())
}

/// The role whose icon follows the member's name (GEL-82): their highest
/// custom role that has one, whichever role colours the name.
pub fn icon_role<'a>(member: &Member, server: &'a ServerDetail) -> Option<&'a ServerRole> {
    highest(member, server, |r| r.icon.is_some())
}

/// The role the member is listed under while online (GEL-321, web
/// `groupRole`): their highest role shown apart in the member list.
pub fn group_role<'a>(member: &Member, server: &'a ServerDetail) -> Option<&'a ServerRole> {
    highest(member, server, |r| r.hoist)
}

pub fn rank_of(user: Uuid, server: &ServerDetail) -> Rank {
    if is_owner(user, server) {
        return Rank::Owner;
    }
    held(user, server)
        .filter(|r| !r.self_assignable)
        .map(|r| r.position)
        .min()
        .map_or(Rank::Base, Rank::Role)
}

/// Whether `actor` ranks strictly above `role`: holding it as one's top
/// role is not enough.
pub fn outranks_role(actor: Uuid, role: &ServerRole, server: &ServerDetail) -> bool {
    rank_of(actor, server) > Rank::Role(role.position)
}

/// Whether `actor` ranks strictly above `target`: never oneself, never
/// the owner, and a member without roles nobody.
pub fn outranks_member(actor: Uuid, target: Uuid, server: &ServerDetail) -> bool {
    rank_of(actor, server) > rank_of(target, server)
}

/// Every flag for the owner and for a holder of a role with
/// `administrator` (GEL-319), else the union of "Alle Mitglieder" and the
/// roles held, in canonical order.
pub fn effective_permissions(user: Uuid, server: &ServerDetail) -> Vec<Permission> {
    let holds = |p: &Permission| {
        server.server.member_permissions.contains(p)
            || held(user, server).any(|r| r.permissions.contains(p))
    };
    if is_owner(user, server) || holds(&Permission::Administrator) {
        return Permission::ALL.to_vec();
    }
    Permission::ALL.into_iter().filter(holds).collect()
}

/// Whether `actor` may switch `permission` on: only flags one holds.
pub fn can_grant(actor: Uuid, permission: Permission, server: &ServerDetail) -> bool {
    effective_permissions(actor, server).contains(&permission)
}

/// Whether `actor` may switch `administrator` on or off: the owner alone
/// (`403 administrator_owner_only`).
pub fn can_switch_administrator(actor: Uuid, server: &ServerDetail) -> bool {
    is_owner(actor, server)
}

/// Whether `actor` still holds `manage_server` in `after`, a state the
/// editor would send.
pub fn keeps_manage_server(actor: Uuid, after: &ServerDetail) -> bool {
    can_grant(actor, Permission::ManageServer, after)
}

/// The custom role ids, highest first: by position, then id.
pub fn role_order(server: &ServerDetail) -> Vec<Uuid> {
    let mut roles: Vec<&ServerRole> = server.roles.iter().collect();
    roles.sort_by(|a, b| a.position.cmp(&b.position).then(a.id.cmp(&b.id)));
    roles.into_iter().map(|r| r.id).collect()
}

/// The roles members pick for themselves (GEL-163), highest first.
pub fn self_assignable(server: &ServerDetail) -> Vec<&ServerRole> {
    let mut roles: Vec<&ServerRole> = server.roles.iter().filter(|r| r.self_assignable).collect();
    roles.sort_by_key(|r| (r.position, r.id));
    roles
}

/// The order with `role` one step `direction`, when `actor` may make that
/// move: they outrank the role and the one it trades places with.
pub fn moved(
    actor: Uuid,
    role: Uuid,
    direction: Direction,
    server: &ServerDetail,
) -> Option<Vec<Uuid>> {
    let mut order = role_order(server);
    let at = order.iter().position(|id| *id == role)?;
    let other = match direction {
        Direction::Up => at.checked_sub(1)?,
        Direction::Down => Some(at + 1).filter(|i| *i < order.len())?,
    };
    let outranks = |id: Uuid| {
        server
            .role(id)
            .is_some_and(|r| outranks_role(actor, r, server))
    };
    if !(outranks(order[at]) && outranks(order[other])) {
        return None;
    }
    order.swap(at, other);
    Some(order)
}

pub fn can_move(actor: Uuid, role: Uuid, direction: Direction, server: &ServerDetail) -> bool {
    moved(actor, role, direction, server).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OWNER: u128 = 1;
    const MOD: u128 = 2;
    const REGULAR: u128 = 3;
    const PLAIN: u128 = 4;
    const ALSO_MOD: u128 = 5;
    /// Roles, highest first.
    const ADMIN_ROLE: u128 = 10;
    const MOD_ROLE: u128 = 11;
    const REGULAR_ROLE: u128 = 12;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// Admin (manage_server, moderate_members) over Moderation
    /// (manage_server, manage_messages) over Stammgäste (send_files);
    /// "Alle Mitglieder" sends messages. Positions have gaps, as servers
    /// that deleted roles keep them.
    fn server() -> ServerDetail {
        let member = |user: u128, role: &str, roles: &[u128]| {
            json!({
                "user_id": id(user), "name": format!("m{user}"), "username": format!("m{user}"), "deactivated": false, "bot": false,
                "avatar_url": null,
                "joined_at": "2026-10-01T00:00:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": role,
                "role_ids": roles.iter().map(|r| id(*r)).collect::<Vec<_>>(),
            })
        };
        let role = |n: u128, position: i32, permissions: &[&str]| {
            json!({
                "id": id(n), "server_id": id(100), "name": format!("r{n}"),
                "color": "blue", "permissions": permissions, "position": position,
                "created_at": "2026-10-01T00:00:00Z",
            })
        };
        serde_json::from_value(json!({
            "id": id(100), "name": "Filmclub", "owner_id": id(OWNER), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "member_permissions": ["send_messages"], "blocked": false,
            "categories": [], "channels": [],
            "members": [
                member(OWNER, "owner", &[]),
                member(MOD, "member", &[MOD_ROLE, REGULAR_ROLE]),
                member(REGULAR, "member", &[REGULAR_ROLE]),
                member(PLAIN, "member", &[]),
                member(ALSO_MOD, "member", &[MOD_ROLE]),
            ],
            "roles": [
                role(REGULAR_ROLE, 7, &["send_files"]),
                role(ADMIN_ROLE, 0, &["manage_server", "moderate_members"]),
                role(MOD_ROLE, 3, &["manage_server", "manage_messages"]),
            ], "emoji": [],
        }))
        .unwrap()
    }

    fn role(server: &ServerDetail, n: u128) -> &ServerRole {
        server.role(id(n)).unwrap()
    }

    /// GEL-321 (web roles.test.tsx): the name takes the highest role's
    /// colour; the member list groups by the highest role shown apart.
    #[test]
    fn the_top_role_and_the_role_shown_apart_are_the_highest_held() {
        let mut s = server();
        let member = |s: &ServerDetail, n: u128| {
            s.members
                .iter()
                .find(|m| m.user_id == id(n))
                .unwrap()
                .clone()
        };
        let top = |s: &ServerDetail, n: u128| color_role(&member(s, n), s).map(|r| r.id);
        let group = |s: &ServerDetail, n: u128| group_role(&member(s, n), s).map(|r| r.id);
        assert_eq!(top(&s, MOD), Some(id(MOD_ROLE)));
        assert_eq!(top(&s, REGULAR), Some(id(REGULAR_ROLE)));
        assert_eq!(top(&s, PLAIN), None);
        assert_eq!(group(&s, MOD), None, "no role is shown apart yet");
        for r in &mut s.roles {
            r.hoist = r.id == id(REGULAR_ROLE);
        }
        assert_eq!(group(&s, MOD), Some(id(REGULAR_ROLE)));
        assert_eq!(top(&s, MOD), Some(id(MOD_ROLE)));
        assert_eq!(group(&s, PLAIN), None);
        // GEL-323: a role without a colour gives none; the highest role
        // that has one colours the name.
        for r in &mut s.roles {
            if r.id == id(MOD_ROLE) {
                r.color = crate::RoleColor::NoColor;
            }
        }
        assert_eq!(top(&s, MOD), Some(id(REGULAR_ROLE)));
        assert_eq!(top(&s, ALSO_MOD), None);
    }

    #[test]
    fn a_rank_is_the_owner_the_top_role_or_none() {
        let s = server();
        assert_eq!(rank_of(id(OWNER), &s), Rank::Owner);
        assert_eq!(rank_of(id(MOD), &s), Rank::Role(3));
        assert_eq!(rank_of(id(REGULAR), &s), Rank::Role(7));
        assert_eq!(rank_of(id(PLAIN), &s), Rank::Base);
        assert!(Rank::Owner > Rank::Role(0));
        assert!(Rank::Role(0) > Rank::Role(3));
        assert!(Rank::Role(99) > Rank::Base);
    }

    /// GEL-163: nobody climbs by picking a role.
    #[test]
    fn a_role_members_pick_gives_no_rank() {
        let mut s = server();
        for r in &mut s.roles {
            r.self_assignable = r.id == id(REGULAR_ROLE);
        }
        assert_eq!(rank_of(id(REGULAR), &s), Rank::Base);
        assert_eq!(rank_of(id(MOD), &s), Rank::Role(3));
        assert_eq!(self_assignable(&s), [role(&s, REGULAR_ROLE)]);
    }

    #[test]
    fn only_a_role_strictly_below_ones_own_is_outranked() {
        let s = server();
        for n in [ADMIN_ROLE, MOD_ROLE, REGULAR_ROLE] {
            assert!(outranks_role(id(OWNER), role(&s, n), &s), "owner, {n}");
            assert!(!outranks_role(id(PLAIN), role(&s, n), &s), "base, {n}");
        }
        assert!(!outranks_role(id(MOD), role(&s, ADMIN_ROLE), &s));
        // One's own top role is equal, not below.
        assert!(!outranks_role(id(MOD), role(&s, MOD_ROLE), &s));
        assert!(outranks_role(id(MOD), role(&s, REGULAR_ROLE), &s));
    }

    #[test]
    fn a_member_is_outranked_only_from_strictly_above() {
        let s = server();
        assert!(outranks_member(id(OWNER), id(MOD), &s));
        assert!(outranks_member(id(OWNER), id(PLAIN), &s));
        assert!(!outranks_member(id(OWNER), id(OWNER), &s));
        assert!(outranks_member(id(MOD), id(REGULAR), &s));
        assert!(outranks_member(id(MOD), id(PLAIN), &s));
        assert!(!outranks_member(id(MOD), id(MOD), &s), "oneself");
        assert!(!outranks_member(id(MOD), id(ALSO_MOD), &s), "the same rank");
        assert!(!outranks_member(id(MOD), id(OWNER), &s));
        assert!(!outranks_member(id(REGULAR), id(MOD), &s));
        assert!(!outranks_member(id(PLAIN), id(REGULAR), &s));
        assert!(!outranks_member(id(PLAIN), id(PLAIN), &s));
    }

    #[test]
    fn only_held_flags_can_be_granted() {
        let s = server();
        assert_eq!(
            effective_permissions(id(MOD), &s),
            [
                Permission::ManageServer,
                Permission::ManageMessages,
                Permission::SendMessages,
                Permission::SendFiles,
            ]
        );
        assert!(can_grant(id(MOD), Permission::ManageMessages, &s));
        assert!(
            can_grant(id(MOD), Permission::SendMessages, &s),
            "via the base"
        );
        assert!(!can_grant(id(MOD), Permission::ModerateMembers, &s));
        for p in Permission::ALL {
            assert!(can_grant(id(OWNER), p, &s), "{p:?}");
        }
    }

    /// A role with `administrator` gives every flag (GEL-319), yet only the
    /// owner switches `administrator` itself.
    #[test]
    fn an_administrator_holds_every_flag_but_only_the_owner_switches_it() {
        let mut s = server();
        s.roles
            .iter_mut()
            .find(|r| r.id == id(REGULAR_ROLE))
            .unwrap()
            .permissions = vec![Permission::Administrator];
        assert_eq!(effective_permissions(id(REGULAR), &s), Permission::ALL);
        assert!(can_grant(id(REGULAR), Permission::ManageChannels, &s));
        assert!(keeps_manage_server(id(REGULAR), &s));
        assert!(!can_switch_administrator(id(REGULAR), &s));
        assert!(!can_switch_administrator(id(MOD), &s));
        assert!(can_switch_administrator(id(OWNER), &s));
        assert!(
            !effective_permissions(id(PLAIN), &s).contains(&Permission::Administrator),
            "a member without the role"
        );
    }

    #[test]
    fn manage_server_is_kept_only_while_a_held_role_or_the_base_gives_it() {
        let mut s = server();
        assert!(keeps_manage_server(id(MOD), &s));
        s.roles
            .iter_mut()
            .find(|r| r.id == id(MOD_ROLE))
            .unwrap()
            .permissions
            .retain(|p| *p != Permission::ManageServer);
        assert!(!keeps_manage_server(id(MOD), &s));
        s.server.member_permissions.push(Permission::ManageServer);
        assert!(keeps_manage_server(id(MOD), &s));
        let mut s = server();
        s.members.retain(|m| m.user_id != id(OWNER));
        assert!(
            keeps_manage_server(id(OWNER), &s),
            "the owner holds it always"
        );
    }

    #[test]
    fn a_move_needs_both_roles_below_ones_own() {
        let s = server();
        let (admin, moderation, regular) = (id(ADMIN_ROLE), id(MOD_ROLE), id(REGULAR_ROLE));
        assert_eq!(role_order(&s), [admin, moderation, regular]);
        // The owner moves anything that has a neighbour that way.
        assert_eq!(
            moved(id(OWNER), regular, Direction::Up, &s),
            Some(vec![admin, regular, moderation])
        );
        assert_eq!(
            moved(id(OWNER), admin, Direction::Down, &s),
            Some(vec![moderation, admin, regular])
        );
        assert!(
            !can_move(id(OWNER), admin, Direction::Up, &s),
            "already on top"
        );
        assert!(
            !can_move(id(OWNER), regular, Direction::Down, &s),
            "already last"
        );
        // Moderation cannot lift Stammgäste over itself, nor move itself.
        assert!(!can_move(id(MOD), regular, Direction::Up, &s));
        assert!(!can_move(id(MOD), moderation, Direction::Down, &s));
        assert!(!can_move(id(MOD), moderation, Direction::Up, &s));
        assert!(!can_move(id(PLAIN), regular, Direction::Up, &s));
        assert!(!can_move(id(OWNER), id(99), Direction::Up, &s), "unknown");
    }

    #[test]
    fn a_member_ranked_above_two_roles_swaps_them() {
        let mut s = server();
        let extra: ServerRole = serde_json::from_value(json!({
            "id": id(13), "server_id": id(100), "name": "r13", "color": "green",
            "permissions": [], "position": 9, "created_at": "2026-10-01T00:00:00Z",
        }))
        .unwrap();
        s.roles.push(extra);
        assert_eq!(
            moved(id(MOD), id(13), Direction::Up, &s),
            Some(vec![id(ADMIN_ROLE), id(MOD_ROLE), id(13), id(REGULAR_ROLE)])
        );
        assert!(can_move(id(MOD), id(REGULAR_ROLE), Direction::Down, &s));
    }
}
