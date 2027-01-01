//! Who may load a GIF through the relay now, and who waits (GEL-1112).
//!
//! A GIF just posted is loaded by everyone who looks at the channel, in the
//! same moment, and each load is over in a fraction of a second. So a load
//! past the limit waits for its turn, in the order they came.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

/// Loads open at once across all accounts. Each holds an upstream connection
/// for up to [`super::MEDIA_TIMEOUT`].
const STREAMS_MAX: usize = 128;
/// Of those, and of the loads in line for them, one account's: more than a
/// page of the picker. Its further loads wait for its own.
const PER_ACCOUNT: usize = 32;
/// Loads that wait, across all accounts; past this one is refused at once.
const WAITING_MAX: usize = 1024;
/// How long a load waits before it is refused: the desktop app gives up after
/// ten seconds.
const WAIT: Duration = Duration::from_secs(8);

pub(super) struct Slots {
    streams: Arc<Semaphore>,
    waiting: Semaphore,
    /// An account has an entry while it loads or waits.
    accounts: Mutex<HashMap<Uuid, Weak<Semaphore>>>,
}

/// Held until the load ends or the client goes away.
pub(super) struct Slot {
    _stream: OwnedSemaphorePermit,
    _account: OwnedSemaphorePermit,
}

impl Slots {
    pub(super) fn new() -> Self {
        Self {
            streams: Arc::new(Semaphore::new(STREAMS_MAX)),
            waiting: Semaphore::new(WAITING_MAX),
            accounts: Mutex::default(),
        }
    }

    /// The account's turn; `None` when too many wait or it takes too long.
    /// Dropping the future gives up the place in line.
    pub(super) async fn take(&self, user_id: Uuid) -> Option<Slot> {
        let _place = self.waiting.try_acquire().ok()?;
        let account = self.account(user_id);
        let turn = async {
            let account = account.acquire_owned().await.ok()?;
            let stream = self.streams.clone().acquire_owned().await.ok()?;
            Some(Slot {
                _stream: stream,
                _account: account,
            })
        };
        tokio::time::timeout(WAIT, turn).await.ok()?
    }

    fn account(&self, user_id: Uuid) -> Arc<Semaphore> {
        let mut accounts = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(account) = accounts.get(&user_id).and_then(Weak::upgrade) {
            return account;
        }
        accounts.retain(|_, account| account.strong_count() > 0);
        let account = Arc::new(Semaphore::new(PER_ACCOUNT));
        accounts.insert(user_id, Arc::downgrade(&account));
        account
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;

    use futures_util::FutureExt;

    use super::*;

    type Turn<'a> = Pin<Box<dyn Future<Output = Option<Slot>> + 'a>>;

    fn account(n: usize) -> Uuid {
        Uuid::from_u128(n as u128)
    }

    /// What the future gives without a wait. Unconstrained: tokio makes a task
    /// yield after some 128 turns in one go, which would look like a wait.
    fn now<F: Future>(turn: F) -> Option<F::Output> {
        tokio::task::unconstrained(turn).now_or_never()
    }

    /// Every slot, held by as few accounts as can: 0 to 3.
    fn full(slots: &Slots) -> Vec<Slot> {
        (0..STREAMS_MAX)
            .map(|n| {
                let turn = now(slots.take(account(n / PER_ACCOUNT)));
                turn.expect("no wait").expect("a slot")
            })
            .collect()
    }

    /// A load that waits.
    fn waits(slots: &Slots, who: usize) -> Turn<'_> {
        let mut turn: Turn<'_> = Box::pin(slots.take(account(who)));
        assert!(now(&mut turn).is_none(), "no free slot");
        turn
    }

    #[tokio::test(start_paused = true)]
    async fn a_load_waits_for_its_turn() {
        let slots = Slots::new();
        let mut held = full(&slots);
        let (mut first, mut second) = (waits(&slots, 10), waits(&slots, 11));
        held.pop();
        assert!(now(&mut second).is_none(), "out of turn");
        let first = now(&mut first).flatten();
        assert!(first.is_some(), "the slot goes to who came first");
        drop(first);
        assert!(second.await.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_ends() {
        let slots = Slots::new();
        let held = full(&slots);
        let start = tokio::time::Instant::now();
        assert!(slots.take(account(10)).await.is_none());
        assert_eq!(start.elapsed(), WAIT);
        drop(held);
        assert!(slots.take(account(10)).await.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn only_so_many_wait() {
        let slots = Slots::new();
        let _held = full(&slots);
        let mut waiting: Vec<Turn<'_>> = (0..WAITING_MAX).map(|n| waits(&slots, 10 + n)).collect();
        let refused = now(slots.take(account(5_000)));
        assert!(refused.expect("no wait").is_none());
        // One goes away: there is a place again.
        waiting.pop();
        let _place = waits(&slots, 5_000);
    }

    #[tokio::test(start_paused = true)]
    async fn who_goes_away_is_skipped() {
        let slots = Slots::new();
        let mut held = full(&slots);
        let (gone, next) = (waits(&slots, 10), waits(&slots, 11));
        drop(gone);
        held.pop();
        assert!(now(next).flatten().is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn one_account_leaves_room_for_the_others() {
        let slots = Slots::new();
        let own: Vec<Slot> = (0..PER_ACCOUNT)
            .map(|_| now(slots.take(account(1))).flatten().unwrap())
            .collect();
        let more = waits(&slots, 1);
        let other = now(slots.take(account(2))).flatten();
        assert!(other.is_some(), "another account does not wait");
        drop(own);
        assert!(more.await.is_some());
        drop(other);
        // Nothing stays of accounts that load nothing.
        drop(slots.take(account(3)).await);
        assert_eq!(slots.accounts.lock().unwrap().len(), 1);
    }
}
