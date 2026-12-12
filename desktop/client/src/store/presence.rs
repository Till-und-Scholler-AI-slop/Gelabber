use super::{State, TYPING_TTL, collation_key, group_of, typing_text};
use crate::models::{Member, PresenceEntry, PresenceMode, PresenceStatus};
use gelabber_i18n::shell;
use std::time::Instant;
use uuid::Uuid;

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

    pub fn presence_of(&self, server: Uuid, user: Uuid) -> PresenceStatus {
        self.presence
            .get(&server)
            .and_then(|m| m.get(&user))
            .copied()
            .unwrap_or(PresenceStatus::Offline)
    }

    /// The member list's groups (`live.ts`): Online (with do not disturb),
    /// Abwesend, Offline, each sorted by name; empty groups left out.
    pub fn member_groups(&self, server: Uuid) -> Vec<(PresenceStatus, Vec<&Member>)> {
        let Some(detail) = self.server_details.get(&server) else {
            return Vec::new();
        };
        let mut groups = Vec::new();
        for status in [
            PresenceStatus::Online,
            PresenceStatus::Idle,
            PresenceStatus::Offline,
        ] {
            let mut members: Vec<&Member> = detail
                .members
                .iter()
                .filter(|m| group_of(self.presence_of(server, m.user_id)) == status)
                .collect();
            members.sort_by_cached_key(|m| collation_key(&m.name));
            if !members.is_empty() {
                groups.push((status, members));
            }
        }
        groups
    }

    // ------------------------------------------------------------- typing

    pub fn apply_typing(&mut self, channel: Uuid, user: Uuid, on: bool, now: Instant) {
        if on {
            self.typing
                .entry(channel)
                .or_default()
                .insert(user, now + TYPING_TTL);
        } else if let Some(map) = self.typing.get_mut(&channel) {
            map.remove(&user);
        }
    }

    /// Drops expired typing entries; true when something changed.
    pub fn prune_typing(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for map in self.typing.values_mut() {
            let before = map.len();
            map.retain(|_, until| *until > now);
            changed |= map.len() != before;
        }
        self.typing.retain(|_, m| !m.is_empty());
        changed
    }

    /// Who types in `channel`, without me, in a stable order.
    pub fn typers(&self, channel: Uuid, now: Instant) -> Vec<Uuid> {
        let me = self.me().map(|u| u.id);
        let mut users: Vec<Uuid> = self
            .typing
            .get(&channel)
            .map(|m| {
                m.iter()
                    .filter(|(u, until)| Some(**u) != me && **until > now)
                    .map(|(u, _)| *u)
                    .collect()
            })
            .unwrap_or_default();
        users.sort();
        users
    }

    /// A display name for a user seen in `channel`'s server or DM.
    pub fn name_of(&self, channel: Uuid, user: Uuid) -> Option<String> {
        if let Some(dm) = self.dm(channel)
            && dm.peer.id == user
        {
            return Some(dm.peer.name.clone());
        }
        let server = self.channel(channel).and_then(|c| c.server_id);
        server
            .and_then(|s| self.server_details.get(&s))
            .and_then(|d| d.members.iter().find(|m| m.user_id == user))
            .map(|m| m.name.clone())
    }

    /// The typing bar's text (`live.ts`), "" when nobody types.
    pub fn typing_text(&self, channel: Uuid, now: Instant) -> String {
        let names: Vec<String> = self
            .typers(channel, now)
            .into_iter()
            // Someone the user blocks types unseen (#565).
            .filter(|u| !self.blocks_user(*u))
            .map(|u| {
                self.name_of(channel, u)
                    .unwrap_or_else(|| shell::someone().into())
            })
            .collect();
        typing_text(&names)
    }

    // -------------------------------------------------------------- voice
}
