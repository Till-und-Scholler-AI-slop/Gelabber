//! What stands on the board as the page draws it: each element with its
//! box and its text's lines, kept until the element changes.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Rect, Ui};
use gelabber_client::{BoardElement, BoardShape, Whiteboard};
use uuid::Uuid;

use super::shapes::{self, NoteText};

#[derive(Clone)]
pub struct Drawn {
    pub element: Arc<BoardElement>,
    pub bounds: Rect,
    pub text: Option<NoteText>,
}

impl Drawn {
    fn of(ui: &Ui, element: Arc<BoardElement>) -> Option<Self> {
        let shape = element.shape.as_ref()?;
        let text = NoteText::of(ui, shape);
        Some(Self {
            bounds: shapes::bounds(shape, text.as_ref()),
            text,
            element,
        })
    }

    pub fn shape(&self) -> Option<&BoardShape> {
        self.element.shape.as_ref()
    }

    pub fn is_note(&self) -> bool {
        self.text.is_some()
    }
}

#[derive(Default)]
pub struct Scene {
    version: Option<u64>,
    /// The lowest first.
    pub elements: Vec<Drawn>,
    /// No new element fits, or maybe none while it is `partial`.
    pub full: bool,
    /// More of the board is on its way.
    pub partial: bool,
}

impl Scene {
    pub fn follow(&mut self, ui: &Ui, board: &Whiteboard) {
        if self.version == Some(board.version()) {
            return;
        }
        self.version = Some(board.version());
        self.full = board.full();
        self.partial = board.partial();
        let mut before: HashMap<Uuid, Drawn> = std::mem::take(&mut self.elements)
            .into_iter()
            .map(|drawn| (drawn.element.id, drawn))
            .collect();
        self.elements = board
            .shown()
            .into_iter()
            .filter_map(|element| match before.remove(&element.id) {
                Some(drawn) if Arc::ptr_eq(&drawn.element, &element) => Some(drawn),
                _ => Drawn::of(ui, element),
            })
            .collect();
    }

    /// Another one after every change of what is shown.
    pub fn version(&self) -> Option<u64> {
        self.version
    }

    pub fn find(&self, id: Uuid) -> Option<&Drawn> {
        self.elements.iter().find(|drawn| drawn.element.id == id)
    }

    /// The box around everything; `None` for an empty board.
    pub fn everything(&self) -> Option<Rect> {
        let boxes = self.elements.iter().map(|drawn| drawn.bounds);
        boxes.reduce(|all, one| all.union(one))
    }
}
