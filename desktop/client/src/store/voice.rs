use super::{
    Occupancy, RAIL_CALL_NAMES_MAX, RAIL_CALLS_MAX, RailCall, RailCallLine, State, StatusRights,
    VoiceCall, VoiceOccupant, collation_key,
};
use crate::models::{CallEntry, Permission, SigFrame, SigKind, TrackKind, VoiceEntry};
use std::collections::HashMap;
use uuid::Uuid;

/// Drops the calls of channels nobody is in: a call ends with its last
/// person (GEL-162).
fn end_empty(calls: Option<&mut HashMap<Uuid, VoiceCall>>, roster: &HashMap<Uuid, VoiceOccupant>) {
    if let Some(calls) = calls {
        calls.retain(|channel, _| roster.values().any(|o| o.channel_id == *channel));
    }
}

impl State {
    /// A `sig` frame into the server-wide roster (`voice/roster.ts`).
    pub fn apply_sig(&mut self, sig: &SigFrame) {
        let server = sig.s;
        if sig.t == SigKind::R {
            let snap = sig.snap.as_deref().unwrap_or_default();
            // A v0.24 server leaves `v` out and resends the snapshot on
            // every change: what the live events told holds (remove in
            // v0.26).
            let before = self.voice.remove(&server).unwrap_or_default();
            let told = |e: &VoiceEntry| {
                before
                    .get(&e.u)
                    .is_some_and(|o| o.channel_id == e.c && o.camera)
            };
            let roster = snap
                .iter()
                .map(|e| {
                    (
                        e.u,
                        VoiceOccupant {
                            channel_id: e.c,
                            muted: e.m,
                            deafened: e.d,
                            moderator_muted: e.sm,
                            moderator_deafened: e.sd,
                            camera: e.v.unwrap_or_else(|| told(e)),
                            seat: e.seat,
                        },
                    )
                })
                .collect();
            self.voice.insert(server, roster);
            // Lives by when they began, ties by user id; not in the
            // snapshot's order.
            let mut lives: Vec<&VoiceEntry> = snap.iter().filter(|e| e.s).collect();
            lives.sort_by_key(|e| (e.ls, e.u));
            let mut live: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
            for entry in lives {
                live.entry(entry.c).or_default().push(entry.u);
            }
            self.live.insert(server, live);
            let began = snap
                .iter()
                .filter(|e| e.s)
                .filter_map(|e| Some(((e.c, e.u), e.ls?)))
                .collect();
            let before = self.live_since.insert(server, began).unwrap_or_default();
            self.lives_told(server, &before);
            // The snapshot carries no watches: keep those of people still
            // in a call.
            if let Some(watches) = self.watches.get_mut(&server) {
                let roster = &self.voice[&server];
                for people in watches.values_mut() {
                    people.retain(|u, _| roster.contains_key(u));
                }
                watches.retain(|_, people| !people.is_empty());
            }
            return;
        }
        let (Some(channel), Some(user)) = (sig.c, sig.u) else {
            return;
        };
        let screen_off = sig.t == SigKind::U && sig.k == Some(TrackKind::S);
        if sig.t == SigKind::L || screen_off {
            self.live_ended((server, channel, user));
        }
        let roster = self.voice.entry(server).or_default();
        match sig.t {
            SigKind::J => {
                let previous = roster.get(&user).copied();
                // A camera and a seat belong to their channel.
                let here = previous.filter(|p| p.channel_id == channel);
                roster.insert(
                    user,
                    VoiceOccupant {
                        channel_id: channel,
                        muted: sig.m.or(previous.map(|p| p.muted)).unwrap_or(false),
                        deafened: sig.d.or(previous.map(|p| p.deafened)).unwrap_or(false),
                        moderator_muted: sig.sm,
                        moderator_deafened: sig.sd,
                        camera: here.is_some_and(|p| p.camera),
                        seat: sig.seat.or(here.and_then(|p| p.seat)),
                    },
                );
                end_empty(self.calls.get_mut(&server), roster);
            }
            SigKind::L => {
                // Nobody watches from a channel they left; the watches of a
                // seat in another channel stay, set by that room's `w`.
                if let Some(watches) = self.watches.get_mut(&server)
                    && let Some(people) = watches.get_mut(&channel)
                {
                    people.remove(&user);
                    if people.is_empty() {
                        watches.remove(&channel);
                    }
                }
                let shown = roster.get(&user).map(|o| o.channel_id);
                let live = self.live.entry(server).or_default();
                if let Some(users) = live.get_mut(&channel) {
                    users.retain(|u| *u != user);
                }
                if shown.is_some_and(|c| c != channel) {
                    return;
                }
                roster.remove(&user);
                end_empty(self.calls.get_mut(&server), roster);
                if let Some(old) = shown
                    && let Some(users) = live.get_mut(&old)
                {
                    users.retain(|u| *u != user);
                }
            }
            SigKind::M => {
                if let Some(o) = roster.get_mut(&user) {
                    o.muted = sig.on == Some(true);
                }
            }
            SigKind::D => {
                if let Some(o) = roster.get_mut(&user) {
                    o.deafened = sig.on == Some(true);
                    if o.deafened {
                        o.muted = true;
                    }
                }
            }
            SigKind::Sm => {
                if let Some(o) = roster.get_mut(&user) {
                    o.moderator_muted = sig.on == Some(true);
                }
            }
            SigKind::Sd => {
                if let Some(o) = roster.get_mut(&user) {
                    o.moderator_deafened = sig.on == Some(true);
                }
            }
            SigKind::P if sig.k == Some(TrackKind::S) => {
                let users = self
                    .live
                    .entry(server)
                    .or_default()
                    .entry(channel)
                    .or_default();
                if !users.contains(&user) {
                    users.push(user);
                }
            }
            SigKind::U if sig.k == Some(TrackKind::S) => {
                if let Some(users) = self.live.get_mut(&server).and_then(|l| l.get_mut(&channel)) {
                    users.retain(|u| *u != user);
                }
            }
            SigKind::P | SigKind::U if sig.k == Some(TrackKind::V) => {
                if let Some(o) = roster.get_mut(&user)
                    && o.channel_id == channel
                {
                    o.camera = sig.t == SigKind::P;
                }
            }
            SigKind::Seat => {
                if let Some(o) = roster.get_mut(&user)
                    && o.channel_id == channel
                {
                    o.seat = sig.seat;
                }
            }
            SigKind::W => {
                // The full set of the room: it replaces what was there.
                self.watches
                    .entry(server)
                    .or_default()
                    .entry(channel)
                    .or_default()
                    .insert(user, sig.w.clone().unwrap_or_default());
            }
            _ => {}
        }
    }

    /// The calls of a `sig` `r` snapshot (GEL-162), `ahead` being how far the
    /// server's clock is ahead of this one; `None` from a v0.24 server
    /// (remove in v0.26).
    pub fn apply_calls(
        &mut self,
        server: Uuid,
        calls: Option<&[CallEntry]>,
        ahead: chrono::Duration,
    ) {
        let before = self.calls.remove(&server).unwrap_or_default();
        let Some(calls) = calls else { return };
        let calls = calls
            .iter()
            .map(|entry| {
                let known = before
                    .get(&entry.c)
                    .filter(|call| call.since == entry.since);
                let started_at = match known {
                    Some(call) => call.started_at,
                    None => entry
                        .since
                        .and_then(chrono::DateTime::from_timestamp_millis)
                        .map(|since| since - ahead),
                };
                (
                    entry.c,
                    VoiceCall {
                        since: entry.since,
                        started_at,
                        status: entry.status.clone(),
                    },
                )
            })
            .collect();
        self.calls.insert(server, calls);
    }

    /// The status of a channel's call changed (`vst`, GEL-162).
    pub fn apply_voice_status(&mut self, server: Uuid, channel: Uuid, text: Option<String>) {
        self.calls
            .entry(server)
            .or_default()
            .entry(channel)
            .or_default()
            .status = text;
    }

    /// The call in a voice channel; `None` while it is empty, and on a v0.24
    /// server.
    pub fn call(&self, server: Uuid, channel: Uuid) -> Option<&VoiceCall> {
        self.calls.get(&server)?.get(&channel)
    }

    /// What the user may do with the channel's status (GEL-162, the web's
    /// `statusRights`): who sits there, on any device, sets and clears it;
    /// who manages channels or moderates members clears it from outside.
    /// Nothing on a v0.24 server (remove in v0.26) nor in a role preview
    /// (GEL-110).
    pub fn status_rights(&self, server: Uuid, channel: Uuid) -> StatusRights {
        if !self.calls.contains_key(&server) || self.previewing(server) {
            return StatusRights::default();
        }
        let inside = self.me().is_some_and(|me| {
            self.voice
                .get(&server)
                .and_then(|seats| seats.get(&me.id))
                .is_some_and(|seat| seat.channel_id == channel)
        });
        let manages = self.server(server).is_some_and(|s| {
            s.can(Permission::ManageChannels) || s.can(Permission::ModerateMembers)
        });
        let set = self
            .call(server, channel)
            .is_some_and(|call| call.status.is_some());
        StatusRights {
            set: inside,
            clear: set && (inside || manages),
        }
    }

    /// The people in `channel` other than `owner` who watch `owner`'s Live,
    /// and the others there, each sorted by name (web `watchersOf`). Only
    /// the gateway's sets: the own watch is the call's to add.
    pub fn watchers_of(&self, server: Uuid, channel: Uuid, owner: Uuid) -> (Vec<Uuid>, Vec<Uuid>) {
        let watches = self.watches.get(&server).and_then(|w| w.get(&channel));
        let mut watching = Vec::new();
        let mut not_watching = Vec::new();
        for (user, _) in self.voice_occupants(server, channel) {
            if user == owner {
                continue;
            }
            let watches_owner = watches
                .and_then(|w| w.get(&user))
                .is_some_and(|owners| owners.contains(&owner));
            if watches_owner {
                watching.push(user);
            } else {
                not_watching.push(user);
            }
        }
        (watching, not_watching)
    }

    /// Who sits in a voice channel, sorted by name like the sidebar.
    pub fn voice_occupants(&self, server: Uuid, channel: Uuid) -> Vec<(Uuid, VoiceOccupant)> {
        let mut out: Vec<(Uuid, VoiceOccupant)> = self
            .voice
            .get(&server)
            .map(|r| {
                r.iter()
                    .filter(|(_, o)| o.channel_id == channel)
                    .map(|(u, o)| (*u, *o))
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by_cached_key(|(u, _)| {
            let name = self
                .server_details
                .get(&server)
                .and_then(|d| d.members.iter().find(|m| m.user_id == *u))
                .map(|m| collation_key(&m.name))
                .unwrap_or_default();
            (name, *u)
        });
        out
    }

    /// Whether someone the user blocks is in the voice channel (GEL-155,
    /// the web's `blockedInside`); false until the blocks are read.
    pub fn blocked_inside(&self, server: Uuid, channel: Uuid) -> bool {
        self.voice.get(&server).is_some_and(|seats| {
            seats
                .iter()
                .any(|(user, seat)| seat.channel_id == channel && self.blocks_user(*user))
        })
    }

    /// Whether `server` moves its idle members to `channel` (GEL-198).
    pub fn is_afk_channel(&self, server: Uuid, channel: Uuid) -> bool {
        self.raw_server(server)
            .is_some_and(|v| v.is_afk_channel(channel))
    }

    /// In a voice channel and able to hear it: never away (#566), except in
    /// the server's AFK channel.
    pub(crate) fn call_keeps_online(&self) -> bool {
        let seat = &self.voice_self;
        seat.server
            .zip(seat.channel)
            .is_some_and(|(server, channel)| {
                !seat.deafened && !self.is_afk_channel(server, channel)
            })
    }

    /// How many people are in the voice channel and how many it takes
    /// (GEL-158, the web's `occupancyOf`); `None` without a user limit. A
    /// lowered limit removes nobody: there may be more people in it. The
    /// AFK channel takes everybody (GEL-198).
    pub fn occupancy(&self, server: Uuid, channel: Uuid) -> Option<Occupancy> {
        if self.is_afk_channel(server, channel) {
            return None;
        }
        let limit = self.channel(channel)?.user_limit?;
        let people = self.voice.get(&server).map_or(0, |seats| {
            seats
                .values()
                .filter(|seat| seat.channel_id == channel)
                .count()
        });
        Some(Occupancy { people, limit })
    }

    /// Whether the limit keeps the user out of the voice channel (the web's
    /// `keptOut`): not who is in it already, on another device too, nor who
    /// may moderate members.
    pub fn kept_out(&self, server: Uuid, channel: Uuid) -> bool {
        let inside = self.me().is_some_and(|me| {
            self.voice
                .get(&server)
                .and_then(|seats| seats.get(&me.id))
                .is_some_and(|seat| seat.channel_id == channel)
        });
        let moderates = self
            .raw_server(server)
            .is_some_and(|v| v.can(Permission::ModerateMembers));
        !inside
            && !moderates
            && self
                .occupancy(server, channel)
                .is_some_and(Occupancy::is_full)
    }

    /// Where the account sits in a voice channel on another device
    /// (GEL-304, the web's `seatElsewhere`): its own seat in the roster of
    /// any server, in a channel other than `here`, the one this device's
    /// call is in (`None` outside a call). The first by server and channel
    /// when there are several.
    pub fn seat_elsewhere(&self, here: Option<(Uuid, Uuid)>) -> Option<(Uuid, Uuid)> {
        let me = self.me()?.id;
        self.voice
            .iter()
            .filter_map(|(server, seats)| Some((*server, seats.get(&me)?.channel_id)))
            .filter(|seat| Some(*seat) != here)
            .min()
    }

    /// A server's occupied voice channels as its rail tile tells of them
    /// (`railCalls`): those with a Live first, then the fuller ones, so
    /// the tooltip's few lines name what matters most.
    pub fn rail_calls(&self, server: Uuid) -> Vec<RailCall> {
        let seats = self.voice.get(&server).into_iter().flatten();
        self.calls_among(server, seats.map(|(user, seat)| (*user, seat.channel_id)))
    }

    /// [`Self::rail_calls`] of `seats`, each a person and their channel.
    pub(super) fn calls_among(
        &self,
        server: Uuid,
        seats: impl IntoIterator<Item = (Uuid, Uuid)>,
    ) -> Vec<RailCall> {
        let mut by_channel: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (user, channel) in seats {
            by_channel.entry(channel).or_default().push(user);
        }
        let mut calls: Vec<RailCall> = by_channel
            .into_iter()
            .map(|(channel, mut users)| {
                users.sort();
                let live_users: Vec<Uuid> = users
                    .iter()
                    .copied()
                    .filter(|u| self.is_live(server, channel, *u))
                    .collect();
                RailCall {
                    channel,
                    users,
                    live: !live_users.is_empty(),
                    live_users,
                }
            })
            .collect();
        calls.sort_by_key(|c| (!c.live, std::cmp::Reverse(c.users.len()), c.channel));
        calls
    }

    /// The tooltip's lines for `calls` (`railCallLines`) and how many more
    /// channels there are, named from the server's detail: none until it
    /// is loaded. A channel the detail does not list (one the user may not
    /// see) has no line; a person it does not list is only counted. Who is
    /// live is named first; the signed-in user among them only as
    /// `you_live`.
    pub fn rail_call_lines(&self, server: Uuid, calls: &[RailCall]) -> (Vec<RailCallLine>, usize) {
        let Some(detail) = self.server_details.get(&server) else {
            return (Vec::new(), 0);
        };
        let me = self.me().map(|m| m.id);
        let known = |users: &mut dyn Iterator<Item = &Uuid>| {
            let mut names: Vec<&str> = users
                .filter_map(|u| detail.members.iter().find(|m| m.user_id == *u))
                .map(|m| m.name.as_str())
                .collect();
            names.sort_by_cached_key(|name| collation_key(name));
            names
        };
        let mut lines: Vec<RailCallLine> = calls
            .iter()
            .filter_map(|call| {
                let channel = detail.channels.iter().find(|c| c.id == call.channel)?;
                let you_live = me.is_some_and(|me| call.live_users.contains(&me));
                let mut room = RAIL_CALL_NAMES_MAX - usize::from(you_live);
                let mut live_names = known(&mut call.live_users.iter().filter(|u| Some(**u) != me));
                live_names.truncate(room);
                room -= live_names.len();
                let mut names =
                    known(&mut call.users.iter().filter(|u| !call.live_users.contains(u)));
                names.truncate(room);
                Some(RailCallLine {
                    channel: channel.name.clone(),
                    more: call.users.len() - usize::from(you_live) - live_names.len() - names.len(),
                    live_names: live_names.into_iter().map(str::to_owned).collect(),
                    you_live,
                    names: names.into_iter().map(str::to_owned).collect(),
                    live: call.live,
                })
            })
            .collect();
        let more = lines.len().saturating_sub(RAIL_CALLS_MAX);
        lines.truncate(RAIL_CALLS_MAX);
        (lines, more)
    }

    /// When the Live of `user` in `channel` began, on the server's clock
    /// (ms); none until a roster told it.
    pub fn live_since(&self, server: Uuid, channel: Uuid, user: Uuid) -> Option<u64> {
        self.live_since.get(&server)?.get(&(channel, user)).copied()
    }

    pub fn is_live(&self, server: Uuid, channel: Uuid, user: Uuid) -> bool {
        self.live
            .get(&server)
            .and_then(|l| l.get(&channel))
            .is_some_and(|users| users.contains(&user))
    }

    // ------------------------------------------------------------- topics
}
