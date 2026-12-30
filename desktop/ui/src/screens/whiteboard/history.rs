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
    /// What brings the undone steps back, the last one undone on top.
    undone: Vec<Step>,
}

/// What undoes `step` on the board, where `get` finds an element, and the
/// step that undoes that again. `None` once it changes nothing any more.
fn turn(
    step: Step,
    get: &impl Fn(Uuid) -> Option<Arc<BoardElement>>,
) -> Option<(Vec<Undoing>, Step)> {
    match step {
        Step::Added(ids) => {
            let there: Vec<_> = ids.into_iter().filter_map(get).collect();
            let undoing: Vec<_> = there.iter().map(|e| Undoing::Remove(e.id)).collect();
            (!undoing.is_empty()).then_some((undoing, Step::Erased(there)))
        }
        Step::Erased(mut elements) => {
            elements.retain(|e| get(e.id).is_none() && e.shape.is_some());
            let put = |e: &Arc<BoardElement>| Some(Undoing::Put(e.id, e.shape.clone()?, e.z));
            let undoing: Vec<_> = elements.iter().filter_map(put).collect();
            let ids = elements.iter().map(|e| e.id).collect();
            (!undoing.is_empty()).then_some((undoing, Step::Added(ids)))
        }
        Step::Changed(before) => {
            let now = get(before.id)?;
            let undoing = Undoing::Change(before.id, before.shape.clone()?);
            Some((vec![undoing], Step::Changed(now)))
        }
    }
}

impl History {
    /// A new step: what was undone before it stays undone.
    pub fn push(&mut self, step: Step) {
        self.undone.clear();
        self.keep(step);
    }

    fn keep(&mut self, step: Step) {
        if self.steps.len() == KEPT {
            self.steps.pop_front();
        }
        self.steps.push_back(step);
    }

    pub fn can_undo(&self) -> bool {
        !self.steps.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Takes the last step that still changes something, and those after
    /// it, whose elements are gone.
    pub fn undo(&mut self, get: impl Fn(Uuid) -> Option<Arc<BoardElement>>) -> Vec<Undoing> {
        while let Some(step) = self.steps.pop_back() {
            if let Some((undoing, back)) = turn(step, &get) {
                self.undone.push(back);
                return undoing;
            }
        }
        Vec::new()
    }

    /// Does the step undone last again.
    pub fn redo(&mut self, get: impl Fn(Uuid) -> Option<Arc<BoardElement>>) -> Vec<Undoing> {
        while let Some(step) = self.undone.pop() {
            if let Some((doing, back)) = turn(step, &get) {
                self.keep(back);
                return doing;
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> Uuid {
        Uuid::from_u128(n as u128)
    }

    fn element(n: usize, x: i32) -> Arc<BoardElement> {
        let element = serde_json::json!({
            "id": id(n), "author_id": id(1000), "z": n, "revision": 1, "kind": "note",
            "data": {"color": "text", "x": x, "y": 0, "text": "Hallo"}
        });
        Arc::new(serde_json::from_value(element).expect("an element"))
    }

    #[test]
    fn the_last_fifty_steps_are_kept_and_gone_elements_skipped() {
        let mut history = History::default();
        for n in 0..60 {
            history.push(Step::Added(vec![id(n)]));
        }
        // Someone else erased the newest one.
        let there = |i: Uuid| (i != id(59)).then(|| element(i.as_u128() as usize, 0));
        assert_eq!(history.undo(there), [Undoing::Remove(id(58))]);
        let mut left = 0;
        while !history.undo(there).is_empty() {
            left += 1;
        }
        assert_eq!(left, 48);
    }

    #[test]
    fn what_was_undone_can_be_done_again_until_something_new_is_drawn() {
        let mut history = History::default();
        history.push(Step::Added(vec![id(1)]));
        history.push(Step::Changed(element(1, 0)));
        let moved = |_| Some(element(1, 40));
        let at_first = |_| Some(element(1, 0));
        let shape = |x| element(1, x).shape.clone().expect("a shape");
        assert_eq!(history.undo(moved), [Undoing::Change(id(1), shape(0))]);
        assert_eq!(history.undo(at_first), [Undoing::Remove(id(1))]);
        assert!(!history.can_undo() && history.can_redo());
        // Back in the order they were drawn, and undone once more.
        assert_eq!(history.redo(|_| None), [Undoing::Put(id(1), shape(0), 1)]);
        assert_eq!(history.redo(at_first), [Undoing::Change(id(1), shape(40))]);
        assert!(history.can_undo() && !history.can_redo());
        assert_eq!(history.undo(moved), [Undoing::Change(id(1), shape(0))]);
        history.push(Step::Added(vec![id(2)]));
        assert!(!history.can_redo());
    }
}
