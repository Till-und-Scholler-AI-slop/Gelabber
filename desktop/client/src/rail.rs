//! How the account arranged its servers on the rail: their order (GEL-189)
//! and the folders that group them (GEL-192; the web's
//! `servers/railLayout.ts` and `servers/rail.ts`). `GET /api/servers`
//! carries both: it answers in order, and each server names its folder. A
//! change on any of the account's devices arrives as the frame `so`, which
//! reads the list again.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use uuid::Uuid;

use crate::Client;
use crate::http::{ApiError, Http};
use crate::models::{RailFolder, Server};
use crate::rank::Direction;
use crate::store::State;

/// Op key of [`Client::arrange_rail`].
pub const ARRANGE_RAIL: &str = "arrange_rail";

/// The longest name of a folder, in characters.
pub const FOLDER_NAME_MAX: usize = 32;

/// The rail, top to bottom, as `PUT /users/me/rail` takes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RailLayout(pub Vec<RailItem>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RailItem {
    Server(Uuid),
    Folder(RailFolder, Vec<Uuid>),
}

impl RailItem {
    pub fn id(&self) -> Uuid {
        match self {
            Self::Server(id) => *id,
            Self::Folder(folder, _) => folder.id,
        }
    }
}

impl Serialize for RailItem {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Folder<'a> {
            #[serde(flatten)]
            look: &'a RailFolder,
            servers: &'a [Uuid],
        }
        let mut item = serializer.serialize_map(Some(1))?;
        match self {
            Self::Server(id) => item.serialize_entry("server", id)?,
            Self::Folder(look, servers) => {
                item.serialize_entry("folder", &Folder { look, servers })?;
            }
        }
        item.end()
    }
}

/// Where something goes: in the folder (`None`: on the rail itself), before
/// the server or folder `before`, or last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailPlace {
    pub folder: Option<Uuid>,
    pub before: Option<Uuid>,
}

/// `items` with `item` before the one at which `before` holds, or last.
fn insert<T>(items: &mut Vec<T>, item: T, before: impl Fn(&T) -> bool) {
    let at = items.iter().position(before).unwrap_or(items.len());
    items.insert(at, item);
}

impl RailLayout {
    pub fn of(servers: &[Server]) -> Self {
        let mut items: Vec<RailItem> = Vec::new();
        for server in servers {
            let Some(own) = server.rail_folder.clone().flatten() else {
                items.push(RailItem::Server(server.id));
                continue;
            };
            let inside = items.iter_mut().find_map(|item| match item {
                RailItem::Folder(folder, inside) if folder.id == own.id => Some(inside),
                _ => None,
            });
            match inside {
                Some(inside) => inside.push(server.id),
                None => items.push(RailItem::Folder(own, vec![server.id])),
            }
        }
        Self(items).dissolved()
    }

    /// Without folders of fewer than two servers: what is left of one
    /// stands in its place, as the server keeps it.
    fn dissolved(self) -> Self {
        let mut items = Vec::with_capacity(self.0.len());
        for item in self.0 {
            match item {
                RailItem::Folder(_, inside) if inside.len() < 2 => {
                    items.extend(inside.into_iter().map(RailItem::Server));
                }
                item => items.push(item),
            }
        }
        Self(items)
    }

    pub fn folder(&self, id: Uuid) -> Option<(&RailFolder, &[Uuid])> {
        self.0.iter().find_map(|item| match item {
            RailItem::Folder(folder, inside) if folder.id == id => {
                Some((folder, inside.as_slice()))
            }
            _ => None,
        })
    }

    /// The folder the server is in.
    pub fn folder_of(&self, server: Uuid) -> Option<(&RailFolder, &[Uuid])> {
        self.0.iter().find_map(|item| match item {
            RailItem::Folder(folder, inside) if inside.contains(&server) => {
                Some((folder, inside.as_slice()))
            }
            _ => None,
        })
    }

    /// What stands beside the server or folder `id`, itself included: the
    /// servers of its folder, or the servers and folders on the rail itself.
    pub fn siblings(&self, id: Uuid) -> Vec<Uuid> {
        match self.folder_of(id) {
            Some((_, inside)) => inside.to_vec(),
            None => self.0.iter().map(RailItem::id).collect(),
        }
    }

    /// Takes `id` out; a folder stays however few it holds then.
    fn take(&mut self, id: Uuid) {
        self.0.retain_mut(|item| {
            if let RailItem::Folder(_, inside) = item {
                inside.retain(|server| *server != id);
            }
            item.id() != id
        });
    }

    /// Moves the server or folder `id` to `place`. A folder goes in no
    /// folder.
    pub fn moved_to(&self, id: Uuid, place: RailPlace) -> Self {
        let own = self.0.iter().find(|item| item.id() == id);
        let folder = matches!(own, Some(RailItem::Folder(..)));
        if place.before == Some(id)
            || (own.is_none() && self.folder_of(id).is_none())
            || place
                .folder
                .is_some_and(|to| folder || self.folder(to).is_none())
        {
            return self.clone();
        }
        let item = own.cloned().unwrap_or(RailItem::Server(id));
        let mut rest = self.clone();
        rest.take(id);
        match place.folder {
            None => insert(&mut rest.0, item, |other| Some(other.id()) == place.before),
            Some(to) => {
                for item in &mut rest.0 {
                    if let RailItem::Folder(folder, inside) = item
                        && folder.id == to
                    {
                        insert(inside, id, |other| Some(*other) == place.before);
                    }
                }
            }
        }
        rest.dissolved()
    }

    /// Moves the server or folder `id` one step along its siblings; at the
    /// end it stays.
    pub fn stepped(&self, id: Uuid, direction: Direction) -> Self {
        let beside = self.siblings(id);
        let Some(at) = beside.iter().position(|other| *other == id) else {
            return self.clone();
        };
        let before = match direction {
            Direction::Up if at > 0 => Some(beside[at - 1]),
            Direction::Down if at + 1 < beside.len() => beside.get(at + 2).copied(),
            _ => return self.clone(),
        };
        let folder = self.folder_of(id).map(|(folder, _)| folder.id);
        self.moved_to(id, RailPlace { folder, before })
    }

    /// A new folder with `servers`, where the first of them stood.
    pub fn grouped(&self, folder: RailFolder, servers: &[Uuid]) -> Self {
        let Some(first) = servers.first() else {
            return self.clone();
        };
        let stood = self.folder_of(*first).map_or(*first, |(own, _)| own.id);
        let mut items = self.clone();
        // Before what the first one stands in or as: its other servers stay
        // there, and the empty rest dissolves.
        insert(
            &mut items.0,
            RailItem::Folder(folder.clone(), Vec::new()),
            |item| item.id() == stood,
        );
        for server in servers {
            items.take(*server);
        }
        for item in &mut items.0 {
            if let RailItem::Folder(made, inside) = item
                && made.id == folder.id
            {
                *inside = servers.to_vec();
            }
        }
        items.dissolved()
    }

    /// Takes the server out of its folder, to right after it.
    pub fn taken_out(&self, server: Uuid) -> Self {
        let Some((folder, _)) = self.folder_of(server) else {
            return self.clone();
        };
        let after = self
            .0
            .iter()
            .skip_while(|item| item.id() != folder.id)
            .nth(1);
        let before = after.map(RailItem::id);
        self.moved_to(
            server,
            RailPlace {
                folder: None,
                before,
            },
        )
    }

    /// The folder's servers in its place.
    pub fn ungrouped(&self, folder: Uuid) -> Self {
        let mut items = Vec::with_capacity(self.0.len());
        for item in &self.0 {
            match item {
                RailItem::Folder(own, inside) if own.id == folder => {
                    items.extend(inside.iter().copied().map(RailItem::Server));
                }
                item => items.push(item.clone()),
            }
        }
        Self(items)
    }

    /// The folder `look.id` with its name and colour.
    pub fn relabelled(&self, look: RailFolder) -> Self {
        let mut layout = self.clone();
        for item in &mut layout.0 {
            if let RailItem::Folder(folder, _) = item
                && folder.id == look.id
            {
                *folder = look.clone();
            }
        }
        layout
    }
}

impl Http {
    async fn set_rail(&self, layout: &RailLayout) -> Result<(), ApiError> {
        self.send(
            reqwest::Method::PUT,
            "/users/me/rail",
            &serde_json::json!({ "items": layout.0 }),
        )
        .await
    }
}

impl State {
    /// Whether the server keeps an arrangement: a v0.30 server does not
    /// (remove in v0.32).
    pub fn arranges_rail(&self) -> bool {
        self.servers.iter().any(|s| s.rail_folder.is_some())
    }

    pub fn rail_layout(&self) -> RailLayout {
        RailLayout::of(&self.servers)
    }

    /// Arranges the list as `layout` has it; a server it leaves out follows
    /// after, in no folder, as the server keeps it.
    pub(crate) fn show_rail(&mut self, layout: &RailLayout) {
        let mut rest = std::mem::take(&mut self.servers);
        let mut take = |id: Uuid, folder: Option<&RailFolder>| {
            if let Some(at) = rest.iter().position(|s| s.id == id) {
                let mut server = rest.remove(at);
                server.rail_folder = Some(folder.cloned());
                self.servers.push(server);
            }
        };
        for item in &layout.0 {
            match item {
                RailItem::Server(id) => take(*id, None),
                RailItem::Folder(folder, inside) => {
                    inside.iter().for_each(|id| take(*id, Some(folder)));
                }
            }
        }
        for mut server in rest {
            server.rail_folder = Some(None);
            self.servers.push(server);
        }
    }
}

impl Client {
    /// Arranges the rail as `change` makes it of the present layout, shown
    /// at once; the answer is the new layout, `None` where nothing changes.
    /// One request at a time: changes made meanwhile go after it as one,
    /// since each write lists every server. A failure brings the last saved
    /// layout back, and op [`ARRANGE_RAIL`] says so.
    pub fn arrange_rail(
        &self,
        change: impl FnOnce(&RailLayout) -> RailLayout,
    ) -> Option<RailLayout> {
        let (mut saved, layout, under_way, epoch) = self.write(|s| {
            if !s.arranges_rail() {
                return None;
            }
            let before = s.rail_layout();
            let after = change(&before);
            if after == before {
                return None;
            }
            s.show_rail(&after);
            let under_way = s.rail_pending.replace(after.clone()).is_some();
            Some((before, after, under_way, s.epoch))
        })?;
        if under_way {
            return Some(layout);
        }
        let this = self.clone();
        let mut sending = layout.clone();
        self.spawn(async move {
            let work = async {
                loop {
                    let answer = this.http().set_rail(&sending).await;
                    let newer = this.write_in(epoch, |s| {
                        let newest = s.rail_pending.take();
                        if answer.is_ok() && newest.as_ref().is_some_and(|l| *l != sending) {
                            s.rail_pending.clone_from(&newest);
                            return newest;
                        }
                        if answer.is_err() {
                            s.show_rail(&saved);
                        }
                        // A read of the list still on its way may hold the
                        // layout from before.
                        s.server_list_read_written = s.server_list_reads_sent;
                        None
                    });
                    match newer.flatten() {
                        Some(layout) => saved = std::mem::replace(&mut sending, layout),
                        None => return answer,
                    }
                }
            };
            this.op_in(epoch, ARRANGE_RAIL, work).await;
            if this.epoch() == epoch {
                this.reload_servers().await;
            }
        });
        Some(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "a (b c) d" is a layout with the folder F of b and c; a second
    /// folder is G. A server's id is its letter.
    fn parse(text: &str) -> RailLayout {
        let mut names = ['F', 'G'].into_iter();
        let mut items = Vec::new();
        let mut open: Option<Vec<Uuid>> = None;
        for letter in text.chars() {
            match letter {
                '(' => open = Some(Vec::new()),
                ')' => items.push(RailItem::Folder(
                    look(names.next().unwrap()),
                    open.take().unwrap(),
                )),
                ' ' => {}
                letter => match &mut open {
                    Some(inside) => inside.push(id(letter)),
                    None => items.push(RailItem::Server(id(letter))),
                },
            }
        }
        RailLayout(items)
    }

    fn id(letter: char) -> Uuid {
        Uuid::from_u128(letter as u128)
    }

    fn look(letter: char) -> RailFolder {
        RailFolder {
            id: id(letter),
            name: None,
            color: None,
        }
    }

    fn print(layout: &RailLayout) -> String {
        let letter = |id: &Uuid| char::from(id.as_u128() as u8).to_string();
        let words: Vec<String> = layout
            .0
            .iter()
            .map(|item| match item {
                RailItem::Server(id) => letter(id),
                RailItem::Folder(_, inside) => {
                    format!(
                        "({})",
                        inside.iter().map(letter).collect::<Vec<_>>().join(" ")
                    )
                }
            })
            .collect();
        words.join(" ")
    }

    #[test]
    fn a_step_goes_along_the_folder_or_the_rail() {
        for (from, what, direction, to) in [
            ("a (b c) d", 'a', Direction::Down, "(b c) a d"),
            ("a (b c) d", 'F', Direction::Down, "a d (b c)"),
            ("a (b c) d", 'b', Direction::Down, "a (c b) d"),
            ("a (b c) d", 'c', Direction::Down, "a (b c) d"),
            ("a (b c) d", 'd', Direction::Down, "a (b c) d"),
            ("a (b c) d", 'd', Direction::Up, "a d (b c)"),
            ("a (b c) d", 'c', Direction::Up, "a (c b) d"),
            ("a (b c) d", 'b', Direction::Up, "a (b c) d"),
        ] {
            let after = parse(from).stepped(id(what), direction);
            assert_eq!(print(&after), to, "{what} {direction:?} in {from}");
        }
    }

    #[test]
    fn a_server_goes_into_a_folder_and_out_behind_it() {
        let into = |from: &str, what| {
            print(&parse(from).moved_to(
                id(what),
                RailPlace {
                    folder: Some(id('F')),
                    before: None,
                },
            ))
        };
        assert_eq!(into("a (b c) d", 'a'), "(b c a) d");
        // The folder it leaves dissolves; a folder goes in no folder.
        assert_eq!(into("(a b) (c d) e", 'c'), "(a b c) d e");
        assert_eq!(into("a (b c) (d e)", 'G'), "a (b c) (d e)");
        // Not one of the account's servers.
        assert_eq!(into("a (b c) d", 'z'), "a (b c) d");

        let out = |from: &str, what| print(&parse(from).taken_out(id(what)));
        assert_eq!(out("a (b c x) d", 'b'), "a (c x) b d");
        assert_eq!(out("a (b c) d", 'b'), "a c b d");
        assert_eq!(out("a (b c) d", 'a'), "a (b c) d");
    }

    #[test]
    fn a_new_folder_stands_where_its_first_server_did() {
        let made = |from: &str, servers: &[char]| {
            let servers: Vec<Uuid> = servers.iter().copied().map(id).collect();
            print(&parse(from).grouped(look('N'), &servers))
        };
        assert_eq!(made("a b c", &['a', 'c']), "(a c) b");
        assert_eq!(made("a b c", &['c', 'a']), "b (c a)");
        assert_eq!(made("a (b c) d", &['c', 'd']), "a (c d) b");
    }

    #[test]
    fn a_folder_dissolves_in_its_place() {
        assert_eq!(print(&parse("a (b c) d").ungrouped(id('F'))), "a b c d");
    }

    #[test]
    fn the_layout_is_written_as_the_server_takes_it() {
        let layout = RailLayout(vec![
            RailItem::Server(id('a')),
            RailItem::Folder(
                RailFolder {
                    name: Some("Spiele".into()),
                    color: Some("teal".into()),
                    ..look('F')
                },
                vec![id('b'), id('c')],
            ),
        ]);
        assert_eq!(
            serde_json::to_value(&layout.0).unwrap(),
            serde_json::json!([
                { "server": id('a') },
                { "folder": {
                    "id": id('F'), "name": "Spiele", "color": "teal",
                    "servers": [id('b'), id('c')],
                } },
            ])
        );
    }
}
