//! "Neue Lives automatisch ansehen" (GEL-222): which of the Lives that start
//! in the own call are watched without a click.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use uuid::Uuid;

const MOST_AT_ONCE: usize = 4;
/// An owner back with a Live this soon only lost the connection: it is the
/// Live from before, and whoever stopped it keeps it stopped.
const SAME_LIVE: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
pub(crate) struct AutoWatch {
    watched: HashSet<Uuid>,
    /// Who left the call while live, and when.
    away: HashMap<Uuid, Instant>,
}

impl AutoWatch {
    /// Whether to watch the Live `owner` just started.
    pub fn takes(&mut self, owner: Uuid, now: Instant) -> bool {
        let same = self
            .away
            .get(&owner)
            .is_some_and(|left| now.duration_since(*left) < SAME_LIVE);
        if same || self.watched.len() >= MOST_AT_ONCE {
            return false;
        }
        self.watched.insert(owner)
    }

    /// `owner`'s Live is not watched any more.
    pub fn released(&mut self, owner: Uuid) {
        self.watched.remove(&owner);
    }

    pub fn owner_left(&mut self, owner: Uuid, now: Instant) {
        self.away.insert(owner, now);
    }

    /// `owner` ended the Live: their next one is a new one.
    pub fn live_ended(&mut self, owner: Uuid) {
        self.away.remove(&owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four at once; one that ends or is stopped frees its place.
    #[test]
    fn four_lives_are_watched_at_once() {
        let now = Instant::now();
        let mut auto = AutoWatch::default();
        let owners: Vec<Uuid> = (1..=6).map(Uuid::from_u128).collect();
        let taken: Vec<bool> = owners[..5].iter().map(|o| auto.takes(*o, now)).collect();
        assert_eq!(taken, [true, true, true, true, false]);
        auto.released(owners[4]);
        assert!(!auto.takes(owners[5], now), "that one held no place");
        auto.released(owners[0]);
        assert!(auto.takes(owners[5], now));
    }

    /// Back within ten seconds it is the Live from before; a Live that ended
    /// is followed by a new one, however soon.
    #[test]
    fn a_live_that_only_lost_its_connection_is_not_a_new_one() {
        let (ada, now) = (Uuid::from_u128(1), Instant::now());
        let mut auto = AutoWatch::default();
        auto.owner_left(ada, now);
        assert!(!auto.takes(ada, now + Duration::from_secs(9)));
        assert!(auto.takes(ada, now + Duration::from_secs(10)));

        auto.released(ada);
        auto.owner_left(ada, now);
        auto.live_ended(ada);
        assert!(auto.takes(ada, now + Duration::from_secs(1)));
    }
}
