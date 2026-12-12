//! Where the reader was before a jump (GEL-314): the back stack's entries
//! and where "Zurück zur vorherigen Stelle" takes the reader for one.
//!
//! An `offset` is where the row's message starts, below the top of the
//! list or of the context view.

use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// The list at its end.
    Latest,
    /// The list with this row on top.
    List { id: Uuid, offset: f32 },
    /// A context of `target` with this row on top.
    Context { target: Uuid, id: Uuid, offset: f32 },
}

/// What going back to a place shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Restore {
    Latest,
    /// The list, this row this far below its top.
    List {
        id: Uuid,
        offset: f32,
    },
    /// A context around `id`, placed this far below its top; it frames
    /// `target`, or none for a place in the list the list no longer holds.
    Context {
        target: Option<Uuid>,
        id: Uuid,
        offset: f32,
    },
}

/// Where `place` is shown again: in the list when it holds the row,
/// otherwise in a context around it.
pub fn restore(place: Place, loaded: impl Fn(Uuid) -> bool) -> Restore {
    match place {
        Place::Latest => Restore::Latest,
        Place::List { id, offset } | Place::Context { id, offset, .. } if loaded(id) => {
            Restore::List { id, offset }
        }
        Place::List { id, offset } => Restore::Context {
            target: None,
            id,
            offset,
        },
        Place::Context { target, id, offset } => Restore::Context {
            target: Some(target),
            id,
            offset,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_shows_in_the_list_when_the_list_holds_its_row() {
        let (a, b, t) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(9));
        let loaded = |id| id == a;
        assert_eq!(restore(Place::Latest, loaded), Restore::Latest);
        assert_eq!(
            restore(
                Place::List {
                    id: a,
                    offset: 40.0
                },
                loaded
            ),
            Restore::List {
                id: a,
                offset: 40.0
            }
        );
        assert_eq!(
            restore(
                Place::Context {
                    target: t,
                    id: a,
                    offset: -8.0
                },
                loaded
            ),
            Restore::List {
                id: a,
                offset: -8.0
            }
        );
        // Otherwise a context around the row, framing what it framed.
        assert_eq!(
            restore(
                Place::Context {
                    target: t,
                    id: b,
                    offset: 12.0
                },
                loaded
            ),
            Restore::Context {
                target: Some(t),
                id: b,
                offset: 12.0
            }
        );
        assert_eq!(
            restore(Place::List { id: b, offset: 5.0 }, loaded),
            Restore::Context {
                target: None,
                id: b,
                offset: 5.0
            }
        );
    }
}
