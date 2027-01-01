use super::{State, TYPING_TTL, Typist, collation_key, group_of, typing_text};
use crate::models::{
    Member, PresenceEntry, PresenceMode, PresenceStatus, ServerRole, Timestamp, TypingStyle,
};
use crate::rank::group_role;
use gelabber_i18n::shell;
use std::time::Instant;
use uuid::Uuid;

/// What a group of the member list is headed by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MemberHeading<'a> {
    /// A role shown apart (GEL-321): its name.
    Role(&'a ServerRole),
    /// Online, Abwesend or Offline.
    Presence(PresenceStatus),
    /// The server's bots (GEL-292), which have no presence.
    Bots,
}

/// A group of the member list: its members, each with their own presence,
/// which the group does not tell: a role's group holds every presence, and
/// Online holds do not disturb too (GEL-111).
#[derive(Clone, Debug, PartialEq)]
pub struct MemberGroup<'a> {
    pub heading: MemberHeading<'a>,
    pub members: Vec<(&'a Member, PresenceStatus)>,
}

impl State {
    pub fn apply_presence(
        &mut self,
        server: Uuid,
        user: Option<Uuid>,
        status: Option<PresenceStatus>,
        snap: Option<&[PresenceEntry]>,
    ) {
        if let Some(snap) = snap {
            let map = snap
                .iter()
                .filter(|e| e.st != PresenceStatus::Offline)
                .map(|e| (e.u, e.st))
                .collect();
            self.presence.insert(server, map);
            return;
        }
        let (Some(user), Some(status)) = (user, status) else {
            return;
        };
        let map = self.presence.entry(server).or_default();
        if status == PresenceStatus::Offline {
            map.remove(&user);
        } else {
            map.insert(user, status);
        }
    }

    /// The manual mode in effect now: an end that passed is automatic.
    pub fn presence_mode_now(&self) -> PresenceMode {
        self.presence_mode.at(chrono::Utc::now())
    }

    /// When the next thing the account timed ends after `now`: a mute, its
    /// presence mode, its status or a server's pause of the ways in. No event
    /// says so; whoever shows them looks again then.
    pub fn next_end(&self, now: Timestamp) -> Option<Timestamp> {
        let settings = self.notification_settings.iter();
        let me = self.me().and_then(|me| me.status_until);
        settings
            .filter_map(|setting| setting.muted_until)
            .chain(self.read.values().filter_map(|read| read.muted_until))
            .chain(self.presence_mode.until)
            .chain(me)
            .chain(self.servers.iter().filter_map(|s| s.joins_pause?.until))
            .filter(|end| *end > now)
            .min()
    }

    pub fn presence_of(&self, server: Uuid, user: Uuid) -> PresenceStatus {
        self.presence
            .get(&server)
            .and_then(|m| m.get(&user))
            .copied()
            .unwrap_or(PresenceStatus::Offline)
    }

    /// The member list's groups (web `groupMembers`, GEL-321): first the
    /// roles shown apart, by rank, each with the online and idle members
    /// whose highest such role it is; then Online (with do not disturb),
    /// Abwesend and Offline with everyone else. Members are by name within
    /// a group, as each is shown there ([`State::shown_member`]); empty
    /// groups are left out.
    pub fn member_groups(&self, server: Uuid) -> Vec<MemberGroup<'_>> {
        let Some(detail) = self.server_details.get(&server) else {
            return Vec::new();
        };
        let mut roles: Vec<&ServerRole> = detail.roles.iter().collect();
        roles.sort_by_key(|r| (r.position, r.id));
        let mut groups: Vec<MemberGroup<'_>> = roles
            .into_iter()
            .map(|r| MemberGroup {
                heading: MemberHeading::Role(r),
                members: Vec::new(),
            })
            .chain(
                [
                    MemberHeading::Presence(PresenceStatus::Online),
                    MemberHeading::Presence(PresenceStatus::Idle),
                    MemberHeading::Bots,
                    MemberHeading::Presence(PresenceStatus::Offline),
                ]
                .map(|heading| MemberGroup {
                    heading,
                    members: Vec::new(),
                }),
            )
            .collect();
        for member in &detail.members {
            let presence = self.presence_of(server, member.user_id);
            let status = group_of(presence);
            let role = (status != PresenceStatus::Offline)
                .then(|| group_role(member, detail))
                .flatten();
            let heading = if member.bot {
                MemberHeading::Bots
            } else {
                role.map_or(MemberHeading::Presence(status), MemberHeading::Role)
            };
            if let Some(group) = groups.iter_mut().find(|g| g.heading == heading) {
                group.members.push((member, presence));
            }
        }
        groups.retain(|g| !g.members.is_empty());
        for group in &mut groups {
            group
                .members
                .sort_by_cached_key(|(m, _)| collation_key(self.shown_member(m).name));
        }
        groups
    }

    // ------------------------------------------------------------- typing

    /// `user` types in their style, or has stopped (`None`).
    pub fn apply_typing(
        &mut self,
        channel: Uuid,
        user: Uuid,
        typing: Option<TypingStyle>,
        now: Instant,
    ) {
        if let Some(style) = typing {
            let until = now + TYPING_TTL;
            self.typing
                .entry(channel)
                .or_default()
                .insert(user, Typist { until, style });
        } else if let Some(map) = self.typing.get_mut(&channel) {
            map.remove(&user);
        }
    }

    /// Drops expired typing entries; true when something changed.
    pub fn prune_typing(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for map in self.typing.values_mut() {
            let before = map.len();
            map.retain(|_, typist| typist.until > now);
            changed |= map.len() != before;
        }
        self.typing.retain(|_, m| !m.is_empty());
        changed
    }

    /// Who types in `channel`, without me and those I block (#565: they type
    /// unseen), in a stable order.
    pub fn typers(&self, channel: Uuid, now: Instant) -> Vec<Uuid> {
        let me = self.me().map(|u| u.id);
        let mut users: Vec<Uuid> = self
            .typing
            .get(&channel)
            .map(|m| {
                m.iter()
                    .filter(|(u, typist)| {
                        Some(**u) != me && typist.until > now && !self.blocks_user(**u)
                    })
                    .map(|(u, _)| *u)
                    .collect()
            })
            .unwrap_or_default();
        users.sort();
        users
    }

    /// The name of a user seen in `channel`'s server, DM or group, as the
    /// reader sees it: in a server as [`State::shown_member`], elsewhere
    /// the viewer's nickname (GEL-313) before the account's name.
    pub fn name_of(&self, channel: Uuid, user: Uuid) -> Option<String> {
        if let Some(dm) = self.dm(channel)
            && dm.peer.id == user
        {
            return Some(self.display_name(user, &dm.peer.name).to_owned());
        }
        if let Some(member) = self
            .group(channel)
            .and_then(|g| g.members.iter().find(|m| m.id == user))
        {
            return Some(self.display_name(user, &member.name).to_owned());
        }
        let server = self.channel(channel).and_then(|c| c.server_id);
        server
            .and_then(|s| self.server_details.get(&s))
            .and_then(|d| d.members.iter().find(|m| m.user_id == user))
            .map(|m| self.shown_member(m).name.to_owned())
    }

    /// The typing bar's text (`live.ts`), "" when nobody types.
    pub fn typing_text(&self, channel: Uuid, now: Instant) -> String {
        let names: Vec<String> = self
            .typers(channel, now)
            .into_iter()
            .map(|u| {
                self.name_of(channel, u)
                    .or_else(|| self.nickname(u).map(str::to_owned))
                    .unwrap_or_else(|| shell::someone().into())
            })
            .collect();
        typing_text(&names)
    }

    /// The style to draw for those typing in `channel`: their own while one
    /// person types, the default for several. `None` when nobody types.
    pub fn typing_style_in(&self, channel: Uuid, now: Instant) -> Option<TypingStyle> {
        match self.typers(channel, now)[..] {
            [] => None,
            [only] => Some(self.typing[&channel][&only].style),
            _ => Some(TypingStyle::default()),
        }
    }
}
