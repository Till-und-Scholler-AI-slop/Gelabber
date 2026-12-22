//! The role editor's view of the hierarchy (GEL-317; web
//! pages/ServerRoles.tsx): which of its controls are off for the member
//! using it, and why. Pure functions of the server as the editor shows
//! it, ahead of the server's answers; the ranks themselves are
//! `gelabber_client::rank`.

use std::collections::HashSet;

use gelabber_client::rank;
use gelabber_client::{Permission, ServerDetail, ServerRole};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::roles::Choice;

/// Why a control of the editor is off for the actor (GEL-317). The owner
/// meets none of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Lock {
    /// The role is not ranked below the actor's highest role.
    Rank,
    /// A switch that is off for a flag the actor does not hold.
    NotHeld,
    /// The change would take the actor's own `manage_server`.
    OwnManageServer,
    /// `administrator`, which only the owner switches (GEL-319).
    OwnerOnly,
    /// Members pick the role for themselves, so it takes no permissions
    /// (GEL-163).
    SelfAssignable,
}

impl Lock {
    pub(super) fn note(self) -> &'static str {
        match self {
            Self::Rank => texts::roles_locked_rank(),
            Self::NotHeld => texts::roles_not_held(),
            Self::OwnManageServer => texts::roles_own_manage_server(),
            Self::OwnerOnly => texts::roles_owner_only(),
            Self::SelfAssignable => texts::roles_self_assignable_lock(),
        }
    }
}

/// Whether `actor` may change `role` at all: name, colour, switches and
/// delete.
pub(super) fn role_lock(actor: Uuid, role: &ServerRole, shown: &ServerDetail) -> Option<Lock> {
    (!rank::outranks_role(actor, role, shown)).then_some(Lock::Rank)
}

/// The lock of `flag`'s switch on the panel `target` (a custom role or
/// "Alle Mitglieder").
pub(super) fn switch_lock(
    actor: Uuid,
    target: Choice,
    flag: Permission,
    shown: &ServerDetail,
) -> Option<Lock> {
    let flags = match target {
        Choice::Owner => return None,
        Choice::Base => &shown.server.member_permissions,
        Choice::Role(id) => {
            let role = shown.role(id)?;
            if let Some(lock) = role_lock(actor, role, shown) {
                return Some(lock);
            }
            if role.self_assignable && !role.permissions.contains(&flag) {
                return Some(Lock::SelfAssignable);
            }
            &role.permissions
        }
    };
    if flag == Permission::Administrator && !rank::can_switch_administrator(actor, shown) {
        return Some(Lock::OwnerOnly);
    }
    if !flags.contains(&flag) {
        return (!rank::can_grant(actor, flag, shown)).then_some(Lock::NotHeld);
    }
    if flag != Permission::ManageServer {
        return None;
    }
    let after = switched_off(target, flag, shown);
    (!rank::keeps_manage_server(actor, &after)).then_some(Lock::OwnManageServer)
}

/// The flags of the panel `target` in `shown`; the owner's has none to
/// switch.
pub(super) fn target_flags(target: Choice, shown: &ServerDetail) -> Option<&Vec<Permission>> {
    match target {
        Choice::Owner => None,
        Choice::Base => Some(&shown.server.member_permissions),
        Choice::Role(id) => shown.role(id).map(|r| &r.permissions),
    }
}

/// `shown` with `flag` switched off on `target`.
fn switched_off(target: Choice, flag: Permission, shown: &ServerDetail) -> ServerDetail {
    let mut after = shown.clone();
    let flags = match target {
        Choice::Owner => return after,
        Choice::Base => &mut after.server.member_permissions,
        Choice::Role(id) => match after.roles.iter_mut().find(|r| r.id == id) {
            Some(role) => &mut role.permissions,
            None => return after,
        },
    };
    flags.retain(|p| *p != flag);
    after
}

/// How many of `in_voice` switching `flag` off on `target` disconnects:
/// for `join_voice`, `speak`, `camera` and `go_live` (GEL-84), the members
/// who hold it now and lack it
/// afterwards, as the API's `access::after_change` takes their seats. The
/// owner keeps every flag.
pub(super) fn voice_losses(
    shown: &ServerDetail,
    in_voice: &HashSet<Uuid>,
    target: Choice,
    flag: Permission,
) -> usize {
    let voice = matches!(
        flag,
        Permission::JoinVoice | Permission::Speak | Permission::Camera | Permission::GoLive
    );
    if !voice || !target_flags(target, shown).is_some_and(|f| f.contains(&flag)) {
        return 0;
    }
    let after = switched_off(target, flag, shown);
    shown
        .members
        .iter()
        .filter(|m| in_voice.contains(&m.user_id))
        .filter(|m| {
            rank::effective_permissions(m.user_id, shown).contains(&flag)
                && !rank::effective_permissions(m.user_id, &after).contains(&flag)
        })
        .count()
}

/// Who stops seeing channels when `view_channels` goes off (GEL-103).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SightLoss {
    /// Off on "Alle Mitglieder": every member without a role that has it,
    /// new members included.
    Base,
    /// Off on a custom role: this many members hold it through no other
    /// role.
    Members(usize),
}

/// What switching `flag` off on `target` hides, to ask before: on "Alle
/// Mitglieder" always, on a custom role only when members would then see
/// no channel. `None` for any other flag or a switch that is off already.
/// The owner and administrators keep every flag.
pub(super) fn sight_loss(
    shown: &ServerDetail,
    target: Choice,
    flag: Permission,
) -> Option<SightLoss> {
    if flag != Permission::ViewChannels
        || !target_flags(target, shown).is_some_and(|f| f.contains(&flag))
    {
        return None;
    }
    let Choice::Role(_) = target else {
        return Some(SightLoss::Base);
    };
    let after = switched_off(target, flag, shown);
    let blind = shown
        .members
        .iter()
        .filter(|m| {
            rank::effective_permissions(m.user_id, shown).contains(&flag)
                && !rank::effective_permissions(m.user_id, &after).contains(&flag)
        })
        .count();
    (blind > 0).then_some(SightLoss::Members(blind))
}

/// Whether switching `flag` off on `target` takes `manage_server` from a
/// role `actor` holds (every member holds "Alle Mitglieder"). The switch
/// is open only while the actor keeps it through another role
/// ([`switch_lock`]); the owner holds no role that matters.
pub(super) fn own_manage_off(
    actor: Uuid,
    shown: &ServerDetail,
    target: Choice,
    flag: Permission,
) -> bool {
    if flag != Permission::ManageServer
        || rank::rank_of(actor, shown) == rank::Rank::Owner
        || !target_flags(target, shown).is_some_and(|f| f.contains(&flag))
    {
        return false;
    }
    match target {
        Choice::Owner => false,
        Choice::Base => true,
        Choice::Role(id) => shown
            .members
            .iter()
            .any(|m| m.user_id == actor && m.role_ids.contains(&id)),
    }
}

/// The lock of "Rolle löschen".
pub(super) fn delete_lock(actor: Uuid, role: &ServerRole, shown: &ServerDetail) -> Option<Lock> {
    role_lock(actor, role, shown).or_else(|| {
        let mut after = shown.clone();
        after.roles.retain(|r| r.id != role.id);
        (!rank::keeps_manage_server(actor, &after)).then_some(Lock::OwnManageServer)
    })
}

/// The lock of giving `role` to members: a role ranked too high, or one
/// carrying a flag the actor lacks.
pub(super) fn add_lock(actor: Uuid, role: &ServerRole, shown: &ServerDetail) -> Option<Lock> {
    role_lock(actor, role, shown).or_else(|| {
        let held = rank::effective_permissions(actor, shown);
        (!role.permissions.iter().all(|p| held.contains(p))).then_some(Lock::NotHeld)
    })
}

/// The roles `actor` may put on an invite link (GEL-127), in list order:
/// with `manage_server` those they may give someone, but never an
/// administrator role.
pub(crate) fn link_roles(actor: Uuid, server: &ServerDetail) -> Vec<ServerRole> {
    if !rank::effective_permissions(actor, server).contains(&Permission::ManageServer) {
        return Vec::new();
    }
    rank::role_order(server)
        .into_iter()
        .filter_map(|id| server.role(id))
        .filter(|role| {
            !role.permissions.contains(&Permission::Administrator)
                && add_lock(actor, role, server).is_none()
        })
        .cloned()
        .collect()
}

/// The lock of duplicating `role`: those of giving it, since the copy has its
/// rank and flags; and a copy of an administrator role is a new one, which
/// only the owner makes (GEL-319).
pub(super) fn duplicate_lock(actor: Uuid, role: &ServerRole, shown: &ServerDetail) -> Option<Lock> {
    add_lock(actor, role, shown).or_else(|| {
        (role.permissions.contains(&Permission::Administrator)
            && !rank::can_switch_administrator(actor, shown))
        .then_some(Lock::OwnerOnly)
    })
}

/// The lock of taking `role` from `member`: a role ranked too high, or the
/// actor's own role that gives them their `manage_server`.
pub(super) fn remove_lock(
    actor: Uuid,
    role: &ServerRole,
    member: Uuid,
    shown: &ServerDetail,
) -> Option<Lock> {
    role_lock(actor, role, shown).or_else(|| {
        let mut after = shown.clone();
        if let Some(m) = after.members.iter_mut().find(|m| m.user_id == member) {
            m.role_ids.retain(|id| *id != role.id);
        }
        (!rank::keeps_manage_server(actor, &after)).then_some(Lock::OwnManageServer)
    })
}

/// A row of a member's role picker.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PickerRow {
    pub(super) role: ServerRole,
    pub(super) held: bool,
    /// Shown checked and off: a held role the actor may not take away.
    pub(super) locked: bool,
}

/// The roles the actor may give `member` (ranked below the actor's own,
/// with flags the actor holds), and the roles `member` holds, in list
/// order.
pub(super) fn picker_rows(actor: Uuid, member: Uuid, shown: &ServerDetail) -> Vec<PickerRow> {
    let held: Vec<Uuid> = shown
        .members
        .iter()
        .find(|m| m.user_id == member)
        .map(|m| m.role_ids.clone())
        .unwrap_or_default();
    rank::role_order(shown)
        .into_iter()
        .filter_map(|id| shown.role(id).cloned())
        .filter_map(|role| {
            if held.contains(&role.id) {
                let locked = remove_lock(actor, &role, member, shown).is_some();
                Some(PickerRow {
                    role,
                    held: true,
                    locked,
                })
            } else {
                add_lock(actor, &role, shown)
                    .is_none()
                    .then_some(PickerRow {
                        role,
                        held: false,
                        locked: false,
                    })
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testkit::{HOME, LENA, MODERATION, STAMMGAESTE, workspace};

    const KAI: Uuid = Uuid::from_u128(0x4a);
    const MIA: Uuid = Uuid::from_u128(0x4b);

    fn id(text: &str) -> Uuid {
        text.parse().unwrap()
    }

    /// Wohnzimmer, Lena's: Moderation over Stammgäste. Kai holds
    /// `kai_roles`, Mia holds `mia_roles`; Moderation manages the server.
    fn server(kai_roles: &[&str], mia_roles: &[&str]) -> ServerDetail {
        let mut detail: ServerDetail =
            serde_json::from_value(workspace("GET", &format!("/servers/{HOME}")).unwrap().body)
                .unwrap();
        let mut member = detail.members[0].clone();
        member.role = gelabber_client::Role::Member;
        for (user, roles) in [(KAI, kai_roles), (MIA, mia_roles)] {
            member.user_id = user;
            member.role_ids = roles.iter().map(|r| id(r)).collect();
            detail.members.push(member.clone());
        }
        detail
            .roles
            .iter_mut()
            .find(|r| r.id == id(MODERATION))
            .unwrap()
            .permissions
            .push(Permission::ManageServer);
        detail
    }

    fn role(detail: &ServerDetail, which: &str) -> ServerRole {
        detail.role(id(which)).unwrap().clone()
    }

    #[test]
    fn a_role_at_or_above_ones_own_is_locked_whole() {
        let s = server(&[MODERATION], &[]);
        let moderation = role(&s, MODERATION);
        assert_eq!(role_lock(KAI, &moderation, &s), Some(Lock::Rank));
        assert_eq!(delete_lock(KAI, &moderation, &s), Some(Lock::Rank));
        for flag in Permission::ALL {
            let lock = switch_lock(KAI, Choice::Role(moderation.id), flag, &s);
            assert_eq!(lock, Some(Lock::Rank), "{flag:?}");
        }
        let regulars = role(&s, STAMMGAESTE);
        assert_eq!(role_lock(KAI, &regulars, &s), None);
        assert_eq!(delete_lock(KAI, &regulars, &s), None);
        // The owner meets no lock anywhere.
        for which in [MODERATION, STAMMGAESTE] {
            let r = role(&s, which);
            assert_eq!(role_lock(id(LENA), &r, &s), None);
            assert_eq!(delete_lock(id(LENA), &r, &s), None);
            for flag in Permission::ALL {
                assert_eq!(switch_lock(id(LENA), Choice::Role(r.id), flag, &s), None);
                assert_eq!(switch_lock(id(LENA), Choice::Base, flag, &s), None);
            }
        }
    }

    #[test]
    fn a_switch_that_is_off_needs_the_flag_held() {
        let s = server(&[MODERATION], &[]);
        let regulars = Choice::Role(id(STAMMGAESTE));
        for target in [regulars, Choice::Base] {
            // Moderation gives Kai these.
            for held in [Permission::ManageServer, Permission::ModerateMembers] {
                assert_eq!(switch_lock(KAI, target, held, &s), None, "{held:?}");
            }
            for lacking in [Permission::ManageChannels, Permission::SendFiles] {
                assert_eq!(
                    switch_lock(KAI, target, lacking, &s),
                    Some(Lock::NotHeld),
                    "{lacking:?}"
                );
            }
        }
        // A flag that is on may go even when one lacks it.
        let mut s = s;
        s.server.member_permissions.push(Permission::SendFiles);
        s.roles
            .iter_mut()
            .find(|r| r.id == id(STAMMGAESTE))
            .unwrap()
            .permissions
            .push(Permission::ManageChannels);
        assert_eq!(
            switch_lock(KAI, Choice::Base, Permission::SendFiles, &s),
            None
        );
        assert_eq!(
            switch_lock(KAI, regulars, Permission::ManageChannels, &s),
            None
        );
    }

    /// Only the owner switches `administrator`, on or off; a role with it
    /// gives its holder every other flag to grant (GEL-319).
    #[test]
    fn only_the_owner_switches_administrator() {
        let mut s = server(&[MODERATION], &[]);
        let regulars = Choice::Role(id(STAMMGAESTE));
        let flag = Permission::Administrator;
        assert_eq!(switch_lock(KAI, regulars, flag, &s), Some(Lock::OwnerOnly));
        assert_eq!(switch_lock(id(LENA), regulars, flag, &s), None);
        assert_eq!(
            switch_lock(KAI, regulars, Permission::ManageChannels, &s),
            Some(Lock::NotHeld)
        );
        s.roles
            .iter_mut()
            .find(|r| r.id == id(MODERATION))
            .unwrap()
            .permissions
            .push(flag);
        assert_eq!(
            switch_lock(KAI, regulars, flag, &s),
            Some(Lock::OwnerOnly),
            "an administrator neither"
        );
        assert_eq!(
            switch_lock(KAI, regulars, Permission::ManageChannels, &s),
            None
        );
        s.roles
            .iter_mut()
            .find(|r| r.id == id(STAMMGAESTE))
            .unwrap()
            .permissions
            .push(flag);
        assert_eq!(
            switch_lock(KAI, regulars, flag, &s),
            Some(Lock::OwnerOnly),
            "nor off"
        );
        // Nor copies a role that has it into a new one.
        let below = s.role(id(STAMMGAESTE)).unwrap();
        assert_eq!(add_lock(KAI, below, &s), None);
        assert_eq!(duplicate_lock(KAI, below, &s), Some(Lock::OwnerOnly));
        assert_eq!(duplicate_lock(id(LENA), below, &s), None);
    }

    /// GEL-163: a role members pick takes no permission, not even from the
    /// owner; one it still shows on can go.
    #[test]
    fn a_role_members_pick_takes_no_permission() {
        let mut s = server(&[MODERATION], &[]);
        for role in &mut s.roles {
            role.self_assignable = true;
        }
        let lock = |role, flag| switch_lock(id(LENA), Choice::Role(id(role)), flag, &s);
        assert_eq!(
            lock(STAMMGAESTE, Permission::Administrator),
            Some(Lock::SelfAssignable)
        );
        assert_eq!(
            lock(STAMMGAESTE, Permission::SendFiles),
            Some(Lock::SelfAssignable)
        );
        assert_eq!(lock(MODERATION, Permission::ManageMessages), None);
        assert_eq!(
            switch_lock(id(LENA), Choice::Base, Permission::GoLive, &s),
            None
        );
    }

    /// Stammgäste ranks over Moderation; Kai holds both and manages the
    /// server through Moderation alone: its switch, its deletion and
    /// taking it from himself would end that. With "Alle Mitglieder"
    /// giving it too, nothing is locked; then the base's switch is the
    /// one that would take it, once Moderation no longer gives it.
    #[test]
    fn what_would_take_ones_own_manage_server_is_locked() {
        let mut s = server(&[STAMMGAESTE, MODERATION], &[]);
        for r in &mut s.roles {
            let moderation = r.id == id(MODERATION);
            r.position = if moderation { 1 } else { 0 };
            r.permissions = if moderation {
                vec![Permission::ManageServer]
            } else {
                Vec::new()
            };
        }
        let moderation = Choice::Role(id(MODERATION));
        let flag = Permission::ManageServer;
        let own = Some(Lock::OwnManageServer);
        assert_eq!(switch_lock(KAI, moderation, flag, &s), own);
        assert_eq!(delete_lock(KAI, &role(&s, MODERATION), &s), own);
        let rows = picker_rows(KAI, KAI, &s);
        let held: Vec<(Uuid, bool, bool)> =
            rows.iter().map(|r| (r.role.id, r.held, r.locked)).collect();
        assert_eq!(
            held,
            [(id(STAMMGAESTE), true, true), (id(MODERATION), true, true)]
        );

        s.server.member_permissions.push(flag);
        assert_eq!(switch_lock(KAI, moderation, flag, &s), None);
        assert_eq!(delete_lock(KAI, &role(&s, MODERATION), &s), None);
        assert_eq!(switch_lock(KAI, Choice::Base, flag, &s), None);
        assert!(!picker_rows(KAI, KAI, &s)[1].locked);

        s.roles
            .iter_mut()
            .find(|r| r.id == id(MODERATION))
            .unwrap()
            .permissions
            .clear();
        assert_eq!(switch_lock(KAI, Choice::Base, flag, &s), own);
    }

    /// The role's Mitglieder (GEL-88): adding needs the role below one's
    /// own and every flag it carries; taking it away is locked only where
    /// it would take one's own `manage_server`, which is never so for
    /// someone else.
    #[test]
    fn a_roles_members_follow_the_ranks_and_the_flags_held() {
        let s = server(&[MODERATION], &[]);
        let moderation = role(&s, MODERATION);
        assert_eq!(add_lock(KAI, &moderation, &s), Some(Lock::Rank));
        assert_eq!(remove_lock(KAI, &moderation, MIA, &s), Some(Lock::Rank));
        let mut regulars = role(&s, STAMMGAESTE);
        assert_eq!(add_lock(KAI, &regulars, &s), None);
        assert_eq!(remove_lock(KAI, &regulars, MIA, &s), None);
        regulars.permissions.push(Permission::ManageChannels);
        assert_eq!(add_lock(KAI, &regulars, &s), Some(Lock::NotHeld));
        assert_eq!(remove_lock(KAI, &regulars, MIA, &s), None);
        assert_eq!(add_lock(id(LENA), &regulars, &s), None);

        // Stammgäste over Moderation, which alone gives Kai manage_server.
        let mut s = server(&[STAMMGAESTE, MODERATION], &[MODERATION]);
        for r in &mut s.roles {
            r.position = if r.id == id(MODERATION) { 1 } else { 0 };
        }
        let moderation = role(&s, MODERATION);
        let own = Some(Lock::OwnManageServer);
        assert_eq!(remove_lock(KAI, &moderation, KAI, &s), own);
        assert_eq!(remove_lock(KAI, &moderation, MIA, &s), None);
        s.server.member_permissions.push(Permission::ManageServer);
        assert_eq!(remove_lock(KAI, &moderation, KAI, &s), None);
    }

    #[test]
    fn the_picker_offers_only_what_one_may_give_and_keeps_what_is_held() {
        // Kai holds Moderation; Mia holds Moderation too.
        let s = server(&[MODERATION], &[MODERATION]);
        let rows = picker_rows(KAI, MIA, &s);
        let seen: Vec<(Uuid, bool, bool)> =
            rows.iter().map(|r| (r.role.id, r.held, r.locked)).collect();
        assert_eq!(
            seen,
            [
                (id(MODERATION), true, true),
                (id(STAMMGAESTE), false, false)
            ]
        );
        // Without Moderation, Mia is not offered it.
        let s = server(&[MODERATION], &[]);
        let ids: Vec<Uuid> = picker_rows(KAI, MIA, &s)
            .iter()
            .map(|r| r.role.id)
            .collect();
        assert_eq!(ids, [id(STAMMGAESTE)]);
        // A role with a flag Kai lacks is not offered either.
        let mut s = s;
        s.roles
            .iter_mut()
            .find(|r| r.id == id(STAMMGAESTE))
            .unwrap()
            .permissions
            .push(Permission::ManageChannels);
        assert!(picker_rows(KAI, MIA, &s).is_empty());
        // The owner gives everything.
        let rows = picker_rows(id(LENA), MIA, &s);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| !r.locked));
    }

    #[test]
    fn a_link_gives_only_what_its_maker_may_give_and_never_administrator() {
        let names = |actor: Uuid, s: &ServerDetail| -> Vec<String> {
            link_roles(actor, s).into_iter().map(|r| r.name).collect()
        };
        let mut s = server(&[MODERATION], &[STAMMGAESTE]);
        assert_eq!(names(id(LENA), &s), ["Moderation", "Stammgäste"]);
        assert_eq!(names(KAI, &s), ["Stammgäste"]);
        assert!(names(MIA, &s).is_empty(), "without manage_server");
        s.roles
            .iter_mut()
            .find(|r| r.id == id(STAMMGAESTE))
            .unwrap()
            .permissions
            .push(Permission::Administrator);
        assert_eq!(names(id(LENA), &s), ["Moderation"]);
        assert!(names(KAI, &s).is_empty());
    }

    /// GEL-103: switching "Kanäle sehen" off on "Alle Mitglieder" always
    /// asks; on a custom role only when someone would then see no channel,
    /// counting those who hold it through no other role.
    #[test]
    fn view_channels_off_asks_who_would_see_nothing() {
        let view = Permission::ViewChannels;
        let give = |s: &mut ServerDetail, which: &str, flag: Permission| {
            s.roles
                .iter_mut()
                .find(|r| r.id == id(which))
                .unwrap()
                .permissions
                .push(flag);
        };
        // Wohnzimmer with "Kanäle sehen" off on "Alle Mitglieder".
        let server = |kai: &[&str], mia: &[&str]| {
            let mut s = server(kai, mia);
            s.server.member_permissions.retain(|p| *p != view);
            s
        };
        let regulars = Choice::Role(id(STAMMGAESTE));
        // Kai and Mia see channels through Stammgäste alone.
        let mut s = server(&[STAMMGAESTE], &[STAMMGAESTE]);
        give(&mut s, STAMMGAESTE, view);
        assert_eq!(sight_loss(&s, regulars, view), Some(SightLoss::Members(2)));
        // Other flags, and a switch that is off, ask nothing.
        assert_eq!(sight_loss(&s, regulars, Permission::SendFiles), None);
        assert_eq!(sight_loss(&s, Choice::Role(id(MODERATION)), view), None);
        assert_eq!(sight_loss(&s, Choice::Base, view), None);
        // Kai keeps it through Moderation.
        let mut s = server(&[STAMMGAESTE, MODERATION], &[STAMMGAESTE]);
        give(&mut s, STAMMGAESTE, view);
        give(&mut s, MODERATION, view);
        assert_eq!(sight_loss(&s, regulars, view), Some(SightLoss::Members(1)));
        // An administrator keeps every flag.
        let mut s = server(&[STAMMGAESTE, MODERATION], &[]);
        give(&mut s, STAMMGAESTE, view);
        give(&mut s, MODERATION, Permission::Administrator);
        assert_eq!(sight_loss(&s, regulars, view), None);
        // Everyone keeps it through "Alle Mitglieder", which always asks.
        let mut s = server(&[STAMMGAESTE], &[]);
        give(&mut s, STAMMGAESTE, view);
        s.server.member_permissions.push(view);
        assert_eq!(sight_loss(&s, regulars, view), None);
        assert_eq!(sight_loss(&s, Choice::Base, view), Some(SightLoss::Base));
        assert_eq!(sight_loss(&s, Choice::Owner, view), None);
    }
}
