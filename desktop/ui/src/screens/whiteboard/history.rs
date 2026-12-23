//! The own steps on the open whiteboard that can be undone (ui-whiteboard
//! §3).

use std::collections::VecDeque;
use std::sync::Arc;

use gelabber_client::{BoardElement, BoardShape};
use uuid::Uuid;

const KEPT: usize = 50;

#[derive(Debug)]
pub enum Step {
    Added(Vec<Uuid>),
    Erased(Vec<Arc<BoardElement>>),
    /// What it was before.
    Changed(Arc<BoardElement>),
}

/// What undoes a step.
#[derive(Debug, PartialEq)]
pub enum Undoing {
    Remove(Uuid),
    Put(Uuid, BoardShape, i64),
    Change(Uuid, BoardShape),
}

#[derive(Debug, Default)]
pub struct History {
    steps: VecDeque<Step>,
}

impl History {
    pub fn push(&mut self, step: Step) {
        if self.steps.len() == KEPT {
            self.steps.pop_front();
        }
        self.steps.push_back(step);
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn clear(&mut self) {
        self.steps.clear();
    }

    /// Takes the last step that still changes something, and those after
    /// it, whose elements are gone.
    pub fn undo(&mut self, there: impl Fn(Uuid) -> bool) -> Vec<Undoing> {
        while let Some(step) = self.steps.pop_back() {
            let undoing: Vec<_> = match step {
                Step::Added(ids) => {
                    let ids = ids.into_iter().filter(|id| there(*id));
                    ids.map(Undoing::Remove).collect()
                }
                Step::Erased(elements) => elements
                    .iter()
                    .filter(|e| !there(e.id))
                    .filter_map(|e| Some(Undoing::Put(e.id, e.shape.clone()?, e.z)))
                    .collect(),
                Step::Changed(before) => before
                    .shape
                    .clone()
                    .filter(|_| there(before.id))
                    .map(|shape| Undoing::Change(before.id, shape))
                    .into_iter()
                    .collect(),
            };
            if !undoing.is_empty() {
                return undoing;
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_fifty_steps_are_kept_and_gone_elements_skipped() {
        let id = |n: usize| Uuid::from_u128(n as u128);
        let mut history = History::default();
        for n in 0..60 {
            history.push(Step::Added(vec![id(n)]));
        }
        // Someone else erased the newest one.
        assert_eq!(history.undo(|i| i != id(59)), [Undoing::Remove(id(58))]);
        let mut left = 0;
        while !history.undo(|_| true).is_empty() {
            left += 1;
        }
        assert_eq!(left, 48);
    }
}
