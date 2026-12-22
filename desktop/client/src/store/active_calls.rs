//! The running calls of all the user's servers (GEL-241,
//! web/src/voice/activeCalls.ts): the rows of "Gerade aktiv" on the friends
//! page, and where one person is for a profile outside a server.

use super::{State, collation_key};
use crate::models::{Channel, ChannelKind, Server, ServerDetail};
use std::cmp::Reverse;
use std::collections::HashMap;
use uuid::Uuid;

/// One row of "Gerade aktiv": a voice channel with people in it
/// (`ActiveCall`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveCall {
    pub server: Uuid,
    pub server_name: String,
    pub channel: Uuid,
    pub channel_name: String,
    /// Who is live first, then friends, then by name; without people the
    /// user blocks and people the detail does not list.
    pub people: Vec<CallPerson>,
    /// Everyone there.
    pub count: usize,
    pub live: bool,
    /// Whose Lives "Zuschauen" watches: not the own, nor a blocked
    /// person's.
    pub watch: Vec<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallPerson {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
}

/// Where a person sits in a voice channel the user may see (`PersonCall`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonCall {
    pub server: Uuid,
    pub server_name: String,
    pub channel: Uuid,
    pub channel_name: String,
    pub live: bool,
}

/// A row on screen; `ended`: its call is over and only its place is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveRow {
    pub call: ActiveCall,
    pub ended: bool,
}

pub fn fresh_rows(calls: Vec<ActiveCall>) -> Vec<ActiveRow> {
    calls
        .into_iter()
        .map(|call| ActiveRow { call, ended: false })
        .collect()
}

/// `calls` in the places `before` gave them, so that no row moves under a
/// pointer: a call that ended keeps its place, new ones come last
/// (`heldRows`).
pub fn held_rows(before: Vec<ActiveRow>, mut calls: Vec<ActiveCall>) -> Vec<ActiveRow> {
    let mut rows: Vec<ActiveRow> = before
        .into_iter()
        .map(|row| {
            match calls
                .iter()
                .position(|c| (c.server, c.channel) == (row.call.server, row.call.channel))
            {
                Some(at) => ActiveRow {
                    call: calls.remove(at),
                    ended: false,
                },
                None => ActiveRow { ended: true, ..row },
            }
        })
        .collect();
    rows.extend(fresh_rows(calls));
    rows
}

fn voice_channel(detail: &ServerDetail, id: Uuid) -> Option<&Channel> {
    detail
        .channels
        .iter()
        .find(|c| c.id == id && c.kind == ChannelKind::Voice)
}

impl State {
    /// The user's servers without those an operator blocked.
    fn open_servers(&self) -> impl Iterator<Item = &Server> {
        self.servers.iter().filter(|server| !server.blocked)
    }

    /// The calls of all servers whose detail is loaded: with a Live first,
    /// then with a friend, then the fuller ones (`activeCalls`). `call` is
    /// the one this device is in: the own seat counts there before the
    /// gateway's echo of it.
    pub fn active_calls(&self, call: Option<(Uuid, Uuid)>) -> Vec<ActiveCall> {
        let me = self.me().map(|me| me.id);
        let friend = |user: &Uuid| {
            self.friends
                .as_ref()
                .is_some_and(|list| list.friends.iter().any(|f| f.user.id == *user))
        };
        let mut calls: Vec<(bool, ActiveCall)> = Vec::new();
        for server in self.open_servers() {
            let Some(detail) = self.detail(server.id) else {
                continue;
            };
            let own = me.zip(
                call.filter(|(s, _)| *s == server.id)
                    .map(|(_, channel)| channel),
            );
            let mut seats: HashMap<Uuid, Uuid> = self
                .voice
                .get(&server.id)
                .into_iter()
                .flatten()
                .map(|(user, seat)| (*user, seat.channel_id))
                .collect();
            seats.extend(own);
            for rail in self.calls_among(server.id, seats) {
                let Some(channel) = voice_channel(detail, rail.channel) else {
                    continue;
                };
                let mut people: Vec<CallPerson> = rail
                    .users
                    .iter()
                    .filter(|user| !self.blocks_user(**user))
                    .filter_map(|user| detail.members.iter().find(|m| m.user_id == *user))
                    .map(|m| CallPerson {
                        id: m.user_id,
                        name: m.name.clone(),
                        avatar_url: m.avatar_url.clone(),
                    })
                    .collect();
                people.sort_by_cached_key(|p| {
                    (
                        !rail.live_users.contains(&p.id),
                        !friend(&p.id),
                        collation_key(&p.name),
                    )
                });
                calls.push((
                    rail.users.iter().any(friend),
                    ActiveCall {
                        server: server.id,
                        server_name: detail.server.name.clone(),
                        channel: channel.id,
                        channel_name: channel.name().to_owned(),
                        people,
                        count: rail.users.len(),
                        live: rail.live,
                        watch: rail
                            .live_users
                            .into_iter()
                            .filter(|user| Some(*user) != me && !self.blocks_user(*user))
                            .collect(),
                    },
                ));
            }
        }
        calls.sort_by_key(|(friend, call)| (!call.live, !friend, Reverse(call.count)));
        calls.into_iter().map(|(_, call)| call).collect()
    }

    /// The channel `user` is live in, otherwise the first one they are in
    /// (`personCall`); nothing of someone the user blocks.
    pub fn person_call(&self, user: Uuid) -> Option<PersonCall> {
        if self.blocks_user(user) {
            return None;
        }
        let mut calls = self.open_servers().filter_map(|server| {
            let seat = self.voice.get(&server.id)?.get(&user)?;
            let detail = self.detail(server.id)?;
            let channel = voice_channel(detail, seat.channel_id)?;
            Some(PersonCall {
                server: server.id,
                server_name: detail.server.name.clone(),
                channel: channel.id,
                channel_name: channel.name().to_owned(),
                live: self.is_live(server.id, channel.id, user),
            })
        });
        let first = calls.next()?;
        if first.live {
            return Some(first);
        }
        Some(calls.find(|call| call.live).unwrap_or(first))
    }

    /// The servers with a call, those where `user` sits when one is named,
    /// each with the channels with people in them that its loaded detail
    /// does not list.
    pub(crate) fn servers_in_call(&self, user: Option<Uuid>) -> Vec<(Uuid, Vec<Uuid>)> {
        self.open_servers()
            .filter_map(|server| {
                let seats = self.voice.get(&server.id)?;
                let here = match user {
                    Some(user) => seats.contains_key(&user),
                    None => !seats.is_empty(),
                };
                if !here {
                    return None;
                }
                let unlisted = match self.raw_detail(server.id) {
                    Some(detail) => seats
                        .values()
                        .map(|seat| seat.channel_id)
                        .filter(|id| !detail.channels.iter().any(|c| c.id == *id))
                        .collect(),
                    None => Vec::new(),
                };
                Some((server.id, unlisted))
            })
            .collect()
    }
}
