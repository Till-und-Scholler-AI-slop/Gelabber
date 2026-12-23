//! Whom a direct message can go to (#563, web dms/people.ts): people already
//! written to first, in DM order, then friends, then everyone else the user
//! shares a server with, by name; with them a DM starts as a request.

use std::collections::HashMap;

use gelabber_client::{Conversation, State, store::collation_key};
use uuid::Uuid;

pub(super) struct Candidate {
    pub id: Uuid,
    pub name: String,
    /// Their username and their nicknames in the shared servers (GEL-91).
    pub other_names: Vec<String>,
    pub avatar: Option<String>,
    /// The shared servers, by name.
    pub servers: Vec<String>,
    /// The listed DM with them.
    pub dm: Option<Uuid>,
    /// A friend: the conversation opens as an ordinary DM.
    pub friend: bool,
}

#[derive(Default)]
struct People {
    list: Vec<Candidate>,
    at: HashMap<Uuid, usize>,
}

impl People {
    fn add(&mut self, id: Uuid, name: &str, avatar: Option<&str>) -> &mut Candidate {
        let at = *self.at.entry(id).or_insert(self.list.len());
        if at == self.list.len() {
            self.list.push(Candidate {
                id,
                name: name.to_owned(),
                other_names: Vec::new(),
                avatar: avatar.map(str::to_owned),
                servers: Vec::new(),
                dm: None,
                friend: false,
            });
        }
        &mut self.list[at]
    }
}

/// `dmCandidates`, from the servers whose details are loaded.
pub(super) fn candidates(s: &State) -> Vec<Candidate> {
    let me = s.me().map(|me| me.id);
    let mut people = People::default();
    for server in &s.servers {
        let members = s.detail(server.id).into_iter().flat_map(|d| &d.members);
        // A bot takes no direct message (GEL-292).
        for m in members.filter(|m| Some(m.user_id) != me && !m.is_bot()) {
            let person = people.add(m.user_id, &m.name, m.avatar_url.as_deref());
            person.servers.push(server.name.clone());
            person.other_names.push(m.username.clone());
            person.other_names.extend(m.nickname.clone());
        }
    }
    let friends = s.friends.iter().flat_map(|f| &f.friends);
    for user in friends.map(|f| &f.user).filter(|user| Some(user.id) != me) {
        let person = people.add(user.id, &user.name, user.avatar_url.as_deref());
        person.friend = true;
        person.other_names.push(user.username.clone());
    }
    // A deleted account (GEL-291) takes no new message.
    let written = s.dms.iter().filter_map(Conversation::as_dm);
    let written: Vec<_> = written.filter(|dm| !dm.peer.deleted).collect();
    for dm in &written {
        // An accepted DM stays open whatever the two share now.
        let peer = &dm.peer;
        people
            .add(peer.id, &peer.name, peer.avatar_url.as_deref())
            .dm = Some(dm.id);
    }
    let order: HashMap<Uuid, usize> = written
        .iter()
        .enumerate()
        .map(|(i, dm)| (dm.id, i))
        .collect();
    let mut list = people.list;
    list.sort_by_cached_key(|p| match p.dm.and_then(|dm| order.get(&dm)) {
        Some(at) => (*at, false, String::new()),
        None => (usize::MAX, !p.friend, collation_key(&p.name)),
    });
    list
}
