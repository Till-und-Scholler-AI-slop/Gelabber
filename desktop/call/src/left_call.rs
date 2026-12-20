//! The Lives watched in the call left last (GEL-222): joining its channel
//! again watches those that still run. A person's next Live asks again
//! (GEL-454), so each is told by when it began.

use std::collections::HashSet;

use uuid::Uuid;

/// A call's server and channel, under the sign-in of `State::epoch`:
/// another sign-in watches nothing of this one's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub sign_in: u64,
    pub server: Uuid,
    pub channel: Uuid,
}

#[derive(Debug)]
pub(crate) struct LeftCall {
    place: Place,
    /// Each owner with when their Live began.
    lives: Vec<(Uuid, u64)>,
}

impl LeftCall {
    /// `since` says when an owner's Live in the channel began. One nothing
    /// told of could not be told from a later one.
    pub fn new(
        place: Place,
        watching: &HashSet<Uuid>,
        since: impl Fn(Uuid) -> Option<u64>,
    ) -> Self {
        let lives = watching
            .iter()
            .filter_map(|owner| Some((*owner, since(*owner)?)))
            .collect();
        Self { place, lives }
    }

    /// Whose Lives to watch on joining `place`.
    pub fn watched(&self, place: Place, since: impl Fn(Uuid) -> Option<u64>) -> HashSet<Uuid> {
        if self.place != place {
            return HashSet::new();
        }
        self.lives
            .iter()
            .filter(|(owner, began)| since(*owner) == Some(*began))
            .map(|(owner, _)| *owner)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADA: Uuid = Uuid::from_u128(1);
    const BEN: Uuid = Uuid::from_u128(2);
    const CEM: Uuid = Uuid::from_u128(3);
    const LOUNGE: Place = Place {
        sign_in: 1,
        server: Uuid::from_u128(7),
        channel: Uuid::from_u128(5),
    };

    #[test]
    fn only_the_same_live_is_watched_again() {
        // Nothing told when Cem's began.
        let since = |owner| [(ADA, 100), (BEN, 200)].into_iter().find(|l| l.0 == owner);
        let left = LeftCall::new(LOUNGE, &[ADA, BEN, CEM].into(), |o| since(o).map(|l| l.1));
        let now = |owner| match owner {
            ADA => Some(100),
            // Ended and begun again.
            BEN => Some(300),
            _ => Some(400),
        };
        assert_eq!(left.watched(LOUNGE, now), [ADA].into());
        assert!(left.watched(LOUNGE, |_| None).is_empty());
    }

    #[test]
    fn another_channel_or_sign_in_watches_nothing() {
        let left = LeftCall::new(LOUNGE, &[ADA].into(), |_| Some(100));
        let none = |place| assert!(left.watched(place, |_| Some(100)).is_empty());
        none(Place {
            channel: BEN,
            ..LOUNGE
        });
        none(Place {
            sign_in: 2,
            ..LOUNGE
        });
        assert_eq!(left.watched(LOUNGE, |_| Some(100)), [ADA].into());
    }
}
