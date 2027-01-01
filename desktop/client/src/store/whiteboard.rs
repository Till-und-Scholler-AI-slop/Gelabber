//! The copy of a server's whiteboard (GEL-284, docs/native/ui-whiteboard.md
//! §4.1), with the account's own changes that the server has not answered
//! yet laid over it, and the cursors of others.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::State;
use crate::http::ApiError;
use crate::whiteboard::{BoardElement, BoardPage, BoardShape};

/// How long someone's cursor stays without a new place.
pub const CURSOR_KEPT: Duration = Duration::from_secs(30);

/// A new element the server has not placed yet lies on top.
const ON_TOP: i64 = i64::MAX / 2;

/// Where someone's pointer is, in board units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardCursor {
    pub x: i32,
    pub y: i32,
    until: Instant,
}

#[derive(Debug, Default)]
pub struct Whiteboard {
    /// The page shows it. Closed, it stays until the own changes are sent.
    open: bool,
    /// The server turned the last opening down, or a read failed.
    failed: bool,
    /// What came so far shows, and more of it is on its way.
    partial: bool,
    loaded: bool,
    /// The whole board was here once.
    whole: bool,
    /// The newest revision heard of.
    newest: u64,
    /// How many elements fit, once read.
    limit: Option<usize>,
    /// Another one after every change of what is shown.
    version: u64,
    cleared: u64,
    elements: HashMap<Uuid, Arc<BoardElement>>,
    /// The revisions of removals.
    removed: HashMap<Uuid, u64>,
    /// Every change up to this revision is in.
    have: u64,
    floor: u64,
    /// The revisions above `have` that came: a hole is before them.
    ahead: BTreeSet<u64>,
    /// `have` at the hole that is being waited for.
    hole: Option<u64>,
    reading: bool,
    read_again: bool,
    own: HashMap<Uuid, Own>,
    /// Whose change goes next.
    queue: VecDeque<Uuid>,
    writing: bool,
    /// The last [`Own::change`] given.
    changes: u64,
    cursors: HashMap<Uuid, BoardCursor>,
}

/// An element as the account wants it; `None`: off the board.
#[derive(Debug)]
struct Own {
    element: Option<Arc<BoardElement>>,
    /// To be put on the board, not changed on it.
    put: bool,
    change: u64,
}

/// One change of the account's own.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BoardChange {
    /// A new element, or one that was erased, with its old place.
    Put {
        shape: BoardShape,
        z: Option<i64>,
    },
    Change(BoardShape),
    Remove,
}

/// What to send for an [`Own`] change.
#[derive(Clone, Debug)]
pub(crate) struct BoardWrite {
    pub id: Uuid,
    pub kind: BoardWriteKind,
    change: u64,
}

#[derive(Clone, Debug)]
pub(crate) enum BoardWriteKind {
    Put(Arc<BoardElement>),
    Change(Arc<BoardElement>),
    Remove,
}

impl Whiteboard {
    /// It shows: read, or the first of its pages.
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// More of what shows is still to come.
    pub fn partial(&self) -> bool {
        self.partial
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// Another one after every clearing.
    pub fn cleared(&self) -> u64 {
        self.cleared
    }

    pub fn cursors(&self) -> impl Iterator<Item = (Uuid, BoardCursor)> {
        self.cursors.iter().map(|(user, cursor)| (*user, *cursor))
    }

    pub fn get(&self, id: Uuid) -> Option<&Arc<BoardElement>> {
        match self.own.get(&id) {
            Some(own) => own.element.as_ref(),
            None => self.elements.get(&id),
        }
    }

    /// Everything on the board, the lowest first, without what this client
    /// cannot draw.
    pub fn shown(&self) -> Vec<Arc<BoardElement>> {
        let mut shown: Vec<_> = self
            .all()
            .filter(|e| e.shape.is_some())
            .map(Arc::clone)
            .collect();
        shown.sort_unstable_by_key(|e| (e.z, e.id));
        shown
    }

    fn all(&self) -> impl Iterator<Item = &Arc<BoardElement>> {
        let own = self.own.values().filter_map(|own| own.element.as_ref());
        let others = self.elements.iter();
        others
            .filter(|(id, _)| !self.own.contains_key(id))
            .map(|(_, element)| element)
            .chain(own)
    }

    /// No new element fits, or while the board is [`Self::partial`], maybe
    /// none: each element still to come has a revision of its own over `have`.
    pub fn full(&self) -> bool {
        let to_come = match self.whole {
            true => 0,
            false => self.newest.saturating_sub(self.have) as usize,
        };
        self.limit
            .is_some_and(|limit| self.all().count() + to_come >= limit)
    }

    /// A frame said that the board is at revision `n`.
    pub(crate) fn heard_of(&mut self, n: u64) {
        self.newest = self.newest.max(n);
    }

    pub(crate) fn set_failed(&mut self, failed: bool) {
        self.failed = failed;
    }

    /// A read is wanted. Its `since`, or `None` when the running one will
    /// ask once more.
    pub(crate) fn begin_read(&mut self) -> Option<u64> {
        self.failed = false;
        if self.reading {
            self.read_again = true;
            return None;
        }
        self.reading = true;
        Some(self.have)
    }

    /// The answer to a read of what changed after `since`. The next `since`
    /// to ask for, if the read goes on.
    pub(crate) fn page(&mut self, since: u64, page: BoardPage) -> Option<u64> {
        // Asked before a reset that came meanwhile.
        if since > self.have || page.floor < self.floor {
            return Some(self.have);
        }
        self.limit = Some(page.limit);
        if page.floor > self.floor {
            if self.have < page.floor {
                self.start_over(page.floor);
                if since > 0 {
                    return Some(0);
                }
            }
            self.floor = page.floor;
        }
        for element in page.elements {
            self.set(element);
        }
        for removal in page.removed {
            self.remove(removal.id, removal.revision);
        }
        self.advance(page.revision);
        self.heard_of(self.have);
        self.version += 1;
        self.partial = page.more;
        self.loaded |= page.more;
        if page.more || std::mem::take(&mut self.read_again) {
            return Some(self.have);
        }
        self.reading = false;
        self.loaded = true;
        self.whole = true;
        None
    }

    pub(crate) fn read_failed(&mut self) {
        self.reading = false;
        self.read_again = false;
        self.failed = true;
    }

    /// `wb` with something other than `on`. Whether the board has to be
    /// read.
    pub(crate) fn apply(
        &mut self,
        n: u64,
        set: Option<BoardElement>,
        del: Option<Uuid>,
        reset: bool,
    ) -> bool {
        if self.is_in(n) {
            return false;
        }
        if reset {
            self.cleared += 1;
            self.start_over(n);
        }
        if let Some(element) = set {
            self.set(element);
        }
        if let Some(id) = del {
            self.remove(id, n);
        }
        if !reset {
            self.ahead.insert(n);
            self.advance(self.have);
        }
        reset
    }

    /// Everything up to revision `floor` is out of date.
    fn start_over(&mut self, floor: u64) {
        self.elements.retain(|_, e| e.revision > floor);
        self.removed.retain(|_, revision| *revision > floor);
        self.ahead = self.ahead.split_off(&(floor + 1));
        self.have = 0;
        self.floor = floor;
        self.version += 1;
    }

    fn advance(&mut self, to: u64) {
        self.have = self.have.max(to);
        self.ahead = self.ahead.split_off(&(self.have + 1));
        while self.ahead.remove(&(self.have + 1)) {
            self.have += 1;
        }
    }

    /// Whether the change with this revision is in, or went with a reset. A
    /// page may still bring elements up to `floor`.
    fn is_in(&self, revision: u64) -> bool {
        revision <= self.have.max(self.floor)
    }

    fn knows(&self, id: Uuid, revision: u64) -> bool {
        let held = self.elements.get(&id).map(|e| e.revision);
        held.max(self.removed.get(&id).copied()) >= Some(revision)
    }

    fn set(&mut self, element: BoardElement) {
        if !self.knows(element.id, element.revision) {
            self.removed.remove(&element.id);
            self.elements.insert(element.id, Arc::new(element));
            self.version += 1;
        }
    }

    fn remove(&mut self, id: Uuid, revision: u64) {
        if !self.knows(id, revision) {
            self.elements.remove(&id);
            self.removed.insert(id, revision);
            self.version += 1;
        }
    }

    /// A hole that nobody waits for yet, by the revision before it.
    pub(crate) fn new_hole(&mut self) -> Option<u64> {
        if self.ahead.is_empty() || self.reading {
            self.hole = None;
            return None;
        }
        let new = self.hole != Some(self.have);
        self.hole = Some(self.have);
        new.then_some(self.have)
    }

    pub(crate) fn hole_stayed(&self, have: u64) -> bool {
        self.open && self.hole == Some(have) && self.have == have && !self.ahead.is_empty()
    }

    /// Shows the account's own change at once. True when the caller has to
    /// start sending, because no sender is running.
    pub(crate) fn change(&mut self, me: Uuid, id: Uuid, change: BoardChange) -> bool {
        self.changes += 1;
        let (element, put) = match change {
            BoardChange::Remove => (None, false),
            BoardChange::Change(shape) => {
                let Some(held) = self.get(id) else {
                    return false;
                };
                let element = BoardElement {
                    shape: Some(shape),
                    ..(**held).clone()
                };
                (Some(element), self.own.get(&id).is_some_and(|own| own.put))
            }
            BoardChange::Put { shape, z } => {
                let element = BoardElement {
                    id,
                    author_id: me,
                    z: z.unwrap_or(ON_TOP + self.changes as i64),
                    revision: 0,
                    shape: Some(shape),
                };
                (Some(element), true)
            }
        };
        let own = Own {
            element: element.map(Arc::new),
            put,
            change: self.changes,
        };
        self.own.insert(id, own);
        if !self.queue.contains(&id) {
            self.queue.push_back(id);
        }
        self.version += 1;
        !std::mem::replace(&mut self.writing, true)
    }

    /// The next change to send, one after the other: elements lie in the
    /// order they arrive in.
    pub(crate) fn next_write(&mut self) -> Option<BoardWrite> {
        let next = self.queue.pop_front().and_then(|id| {
            let own = self.own.get_mut(&id)?;
            let kind = match (own.element.clone(), std::mem::take(&mut own.put)) {
                (None, _) => BoardWriteKind::Remove,
                (Some(element), true) => BoardWriteKind::Put(element),
                (Some(element), false) => BoardWriteKind::Change(element),
            };
            Some(BoardWrite {
                id,
                kind,
                change: own.change,
            })
        });
        self.writing = next.is_some();
        next
    }

    /// The answer to a write: the element as it is now, or `None` for one
    /// that went.
    pub(crate) fn written(
        &mut self,
        write: &BoardWrite,
        answer: Result<Option<BoardElement>, ApiError>,
    ) {
        self.version += 1;
        match answer {
            Ok(Some(element)) if self.is_in(element.revision) => {}
            Ok(Some(element)) => self.set(element),
            Ok(None) => {
                if let Some(gone) = self.elements.remove(&write.id) {
                    self.removed.insert(write.id, gone.revision);
                }
            }
            Err(_) => {
                self.queue.retain(|id| *id != write.id);
                self.own.remove(&write.id);
            }
        }
        if self.own.get(&write.id).map(|own| own.change) == Some(write.change) {
            self.own.remove(&write.id);
        }
    }
}

impl State {
    /// The whiteboard of `server` while its page is open.
    pub fn whiteboard(&self, server: Uuid) -> Option<&Whiteboard> {
        self.whiteboards.get(&server).filter(|board| board.open)
    }

    pub(crate) fn open_whiteboards(&self) -> impl Iterator<Item = Uuid> {
        let open = self.whiteboards.iter().filter(|(_, board)| board.open);
        open.map(|(server, _)| *server)
    }

    pub(crate) fn open_whiteboard(&mut self, server: Uuid) {
        self.whiteboards.entry(server).or_default().open = true;
    }

    pub(crate) fn close_whiteboard(&mut self, server: Uuid) {
        if let Some(board) = self.whiteboards.get_mut(&server) {
            board.open = false;
            board.cursors.clear();
        }
        self.drop_sent_whiteboards();
    }

    pub(crate) fn drop_sent_whiteboards(&mut self) {
        self.whiteboards
            .retain(|_, board| board.open || board.writing);
    }

    /// `wbc`: where `user`'s pointer is, or that it is gone.
    pub(crate) fn apply_board_cursor(
        &mut self,
        server: Uuid,
        user: Uuid,
        at: Option<(i32, i32)>,
        now: Instant,
    ) {
        if self.me().is_some_and(|me| me.id == user) {
            return;
        }
        let Some(board) = self.whiteboards.get_mut(&server) else {
            return;
        };
        match at {
            Some((x, y)) => {
                let until = now + CURSOR_KEPT;
                board.cursors.insert(user, BoardCursor { x, y, until });
            }
            None => {
                board.cursors.remove(&user);
            }
        }
    }

    pub(crate) fn board_cursors_old(&self, now: Instant) -> bool {
        let mut cursors = self.whiteboards.values().flat_map(|b| b.cursors.values());
        cursors.any(|cursor| cursor.until <= now)
    }

    pub(crate) fn drop_old_board_cursors(&mut self, now: Instant) {
        for board in self.whiteboards.values_mut() {
            board.cursors.retain(|_, cursor| cursor.until > now);
        }
    }
}
