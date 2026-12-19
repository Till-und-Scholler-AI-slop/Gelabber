use std::collections::VecDeque;

/// Notices kept for the consumers that have not seen them yet.
const KEPT: usize = 16;

/// The notices of one kind the gateway brought, numbered in the order they
/// came. The popup and the system notification take them from here, once
/// each.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrivals<T> {
    kept: VecDeque<T>,
    /// The number of the newest; 0 before the first.
    newest: u64,
}

impl<T> Default for Arrivals<T> {
    fn default() -> Self {
        Self {
            kept: VecDeque::new(),
            newest: 0,
        }
    }
}

impl<T: Clone> Arrivals<T> {
    pub fn push(&mut self, notice: T) {
        self.newest += 1;
        self.kept.push_back(notice);
        if self.kept.len() > KEPT {
            self.kept.pop_front();
        }
    }

    pub fn newest(&self) -> u64 {
        self.newest
    }

    /// The notices after `seen`, the last one a consumer handled, which
    /// moves on to the newest. A new account counts anew.
    pub fn since(&self, seen: &mut u64) -> Vec<T> {
        if self.newest < *seen {
            *seen = 0;
        }
        let new = usize::try_from(self.newest - *seen).unwrap_or(usize::MAX);
        *seen = self.newest;
        let skipped = self.kept.len().saturating_sub(new);
        self.kept.iter().skip(skipped).cloned().collect()
    }
}
