//! The copy of the board as ui-whiteboard §4.1 describes it.

use serde_json::json;
use uuid::Uuid;

use super::whiteboard::{BoardChange, Whiteboard};
use crate::http::ApiError;
use crate::network::NetworkFault;
use crate::whiteboard::{BoardElement, BoardPage, BoardShape};

const ME: Uuid = Uuid::from_u128(1);

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn element(n: u128, revision: u64) -> BoardElement {
    serde_json::from_value(json!({
        "id": id(n), "author_id": ME, "z": n, "revision": revision, "kind": "pen",
        "data": {"color": "red", "size": "s", "points": [0, 0, revision, 5]}
    }))
    .unwrap()
}

/// `elements` as `(id, revision)`.
fn page(revision: u64, floor: u64, more: bool, elements: &[(u128, u64)]) -> BoardPage {
    let elements: Vec<_> = elements.iter().map(|(n, r)| element(*n, *r)).collect();
    serde_json::from_value(json!({
        "revision": revision, "floor": floor, "more": more, "limit": 5000,
        "elements": elements, "removed": []
    }))
    .unwrap()
}

/// What is on the board, the lowest first, as `(id, revision)`.
fn shown(board: &Whiteboard) -> Vec<(u128, u64)> {
    let shown = board.shown();
    shown.iter().map(|e| (e.id.as_u128(), e.revision)).collect()
}

/// A board read up to revision 3, with two elements.
fn read() -> Whiteboard {
    let mut board = Whiteboard::default();
    assert_eq!(board.begin_read(), Some(0));
    assert_eq!(board.page(0, page(3, 0, false, &[(1, 1), (2, 3)])), None);
    assert!(board.loaded());
    board
}

fn set(board: &mut Whiteboard, n: u128, revision: u64) {
    assert!(!board.apply(revision, Some(element(n, revision)), None, false));
}

fn del(board: &mut Whiteboard, n: u128, revision: u64) {
    assert!(!board.apply(revision, None, Some(id(n)), false));
}

fn refused() -> ApiError {
    ApiError::network(NetworkFault::Unreachable, "away")
}

#[test]
fn frames_in_the_wrong_order_leave_no_hole() {
    let mut board = read();
    set(&mut board, 4, 5);
    let hole = board.new_hole();
    assert!(hole.is_some());
    del(&mut board, 1, 4);
    assert_eq!(board.new_hole(), None);
    assert_eq!(shown(&board), [(2, 3), (4, 5)]);
    // The next read asks for nothing it has.
    assert_eq!(board.begin_read(), Some(5));
}

#[test]
fn a_missing_change_is_read() {
    let mut board = read();
    set(&mut board, 5, 5);
    set(&mut board, 7, 7);
    assert_eq!(board.new_hole(), Some(3));
    assert_eq!(board.new_hole(), None, "it is waited for once");
    assert_eq!(board.begin_read(), Some(3));
    assert_eq!(
        board.page(3, page(7, 0, false, &[(4, 4), (5, 5), (7, 7)])),
        None
    );
    assert_eq!(shown(&board), [(1, 1), (2, 3), (4, 4), (5, 5), (7, 7)]);
    assert_eq!(board.new_hole(), None);
}

#[test]
fn a_reset_during_a_read_starts_it_over() {
    let mut board = Whiteboard::default();
    board.begin_read();
    assert_eq!(board.page(0, page(2, 0, true, &[(1, 1), (2, 2)])), Some(2));
    assert!(board.apply(9, None, None, true));
    assert_eq!(shown(&board), []);
    assert_eq!(board.begin_read(), None, "a read is running");
    set(&mut board, 10, 10);
    // Asked before the reset: none of it is there any more.
    assert_eq!(board.page(2, page(4, 0, false, &[(3, 3), (4, 4)])), Some(0));
    assert_eq!(board.page(0, page(9, 9, false, &[])), Some(10));
    assert_eq!(board.page(10, page(10, 9, false, &[])), None);
    assert_eq!(shown(&board), [(10, 10)]);
}

#[test]
fn a_floor_above_what_is_known_drops_the_copy() {
    let mut board = read();
    board.begin_read();
    // Element 1 went unnoticed; removals up to 6 are not listed any more.
    assert_eq!(board.page(3, page(8, 6, false, &[(8, 8)])), Some(0));
    assert_eq!(shown(&board), []);
    assert_eq!(board.page(0, page(8, 6, false, &[(2, 3), (8, 8)])), None);
    assert_eq!(shown(&board), [(2, 3), (8, 8)]);

    // One that is not above says nothing about the copy.
    board.begin_read();
    assert_eq!(board.page(8, page(9, 8, false, &[(9, 9)])), None);
    assert_eq!(shown(&board), [(2, 3), (8, 8), (9, 9)]);
}

#[test]
fn a_late_change_does_not_bring_an_element_back() {
    let mut board = read();
    del(&mut board, 1, 5);
    set(&mut board, 1, 4);
    assert_eq!(shown(&board), [(2, 3)]);
    // Put back since, it stays for a late removal too.
    set(&mut board, 1, 7);
    del(&mut board, 1, 6);
    assert_eq!(shown(&board), [(1, 7), (2, 3)]);
}

#[test]
fn a_change_from_before_a_reset_stays_off_the_board() {
    let mut board = read();
    assert!(board.apply(6, None, None, true));
    set(&mut board, 4, 5);
    set(&mut board, 5, 6);
    assert_eq!(shown(&board), []);
    assert_eq!(board.begin_read(), Some(0));
    assert_eq!(board.page(0, page(6, 6, false, &[])), None);
    set(&mut board, 4, 4);
    assert_eq!(shown(&board), []);
    // What was drawn since is on it.
    set(&mut board, 7, 7);
    assert_eq!(shown(&board), [(7, 7)]);
    assert_eq!(board.new_hole(), None);
}

#[test]
fn an_own_change_answered_after_a_reset_stays_off_the_board() {
    let mut board = read();
    let put = |n| BoardChange::Put {
        shape: element(n, 1).shape.unwrap(),
        z: None,
    };
    board.change(ME, id(4), put(4));
    board.change(ME, id(5), put(5));
    let before = board.next_write().unwrap();
    // The board was cleared after the server took the first one.
    assert!(board.apply(5, None, None, true));
    board.written(&before, Ok(Some(element(4, 4))));
    assert!(board.get(id(4)).is_none());
    let after = board.next_write().unwrap();
    board.written(&after, Ok(Some(element(5, 6))));
    assert_eq!(shown(&board), [(5, 6)]);
}

#[test]
fn an_own_change_shows_at_once_and_goes_when_it_is_refused() {
    let mut board = read();
    let shape = element(1, 99).shape.unwrap();
    assert!(board.change(ME, id(1), BoardChange::Change(shape.clone())));
    assert_eq!(board.get(id(1)).unwrap().shape, Some(shape));
    let write = board.next_write().unwrap();
    board.written(&write, Err(refused()));
    assert_eq!(board.get(id(1)).unwrap().shape, element(1, 1).shape);
    assert!(board.next_write().is_none());

    // An erased one is back in its old place, under the later one.
    board.change(ME, id(1), BoardChange::Remove);
    let write = board.next_write().unwrap();
    board.written(&write, Ok(None));
    assert_eq!(shown(&board), [(2, 3)], "before the frame says so");
    let put = BoardChange::Put {
        shape: element(1, 1).shape.unwrap(),
        z: Some(1),
    };
    board.change(ME, id(1), put);
    let write = board.next_write().unwrap();
    board.written(&write, Ok(Some(element(1, 5))));
    del(&mut board, 1, 4);
    assert_eq!(shown(&board), [(1, 5), (2, 3)]);
}

/// A later change of an element that is on its way is not undone by the
/// answer to the first one.
#[test]
fn the_newest_own_change_stays_until_it_is_answered() {
    let mut board = read();
    let note = |text: &str| BoardShape::Note {
        color: Default::default(),
        x: 0,
        y: 0,
        text: text.into(),
    };
    let put = |text| BoardChange::Put {
        shape: note(text),
        z: None,
    };
    board.change(ME, id(9), put("eins"));
    let first = board.next_write().unwrap();
    let starts = board.change(ME, id(9), BoardChange::Change(note("zwei")));
    assert!(!starts, "the running one sends it");
    let answer = |revision, text| BoardElement {
        shape: Some(note(text)),
        ..element(9, revision)
    };
    board.written(&first, Ok(Some(answer(4, "eins"))));
    assert_eq!(board.get(id(9)).unwrap().shape, Some(note("zwei")));
    let second = board.next_write().unwrap();
    board.written(&second, Ok(Some(answer(5, "zwei"))));
    assert_eq!(board.get(id(9)).unwrap().revision, 5);
}

#[test]
fn an_unknown_element_is_left_out_and_counts() {
    let mut page = json!({
        "revision": 4, "floor": 0, "more": false, "limit": 3, "removed": [],
        "elements": [element(1, 1), element(2, 2)],
    });
    let elements = page["elements"].as_array_mut().unwrap();
    elements[1]["kind"] = "hologram".into();
    let mut colour = json!(element(3, 3));
    colour["data"]["color"] = "ultraviolet".into();
    elements.push(colour);
    elements.push(json!({"id": 5}));
    let mut board = Whiteboard::default();
    board.begin_read();
    board.page(0, serde_json::from_value(page).unwrap());
    assert_eq!(shown(&board), [(1, 1)]);
    assert!(board.full());
}

#[test]
fn the_first_page_shows_while_the_rest_comes() {
    let mut board = Whiteboard::default();
    board.heard_of(4);
    board.begin_read();
    assert_eq!(board.page(0, page(2, 0, true, &[(1, 1), (2, 2)])), Some(2));
    assert!(board.loaded() && board.partial());
    assert_eq!(shown(&board), [(1, 1), (2, 2)]);

    // What others do meanwhile counts as well.
    set(&mut board, 5, 5);
    del(&mut board, 1, 6);
    assert_eq!(shown(&board), [(2, 2), (5, 5)]);
    assert_eq!(board.page(2, page(4, 0, false, &[(3, 3), (4, 4)])), None);
    assert!(board.loaded() && !board.partial());
    assert_eq!(shown(&board), [(2, 2), (3, 3), (4, 4), (5, 5)]);
}

#[test]
fn a_page_that_fails_leaves_what_shows_and_is_read_again() {
    let mut board = Whiteboard::default();
    board.begin_read();
    board.page(0, page(2, 0, true, &[(1, 1), (2, 2)]));
    board.read_failed();
    assert!(board.loaded() && board.partial() && board.failed());
    assert_eq!(shown(&board), [(1, 1), (2, 2)]);
    assert_eq!(board.begin_read(), Some(2));
    assert_eq!(board.page(2, page(3, 0, false, &[(3, 3)])), None);
    assert!(!board.partial());
}

#[test]
fn nothing_new_goes_on_a_board_whose_rest_may_fill_it() {
    let limited = |revision, more, elements: &[(u128, u64)]| {
        let mut page = page(revision, 0, more, elements);
        page.limit = 4;
        page
    };
    let mut board = Whiteboard::default();
    board.heard_of(9);
    board.begin_read();
    board.page(0, limited(2, true, &[(1, 1), (2, 2)]));
    assert!(board.full(), "seven changes are still to come");
    board.page(2, limited(8, true, &[(3, 8)]));
    assert!(
        board.full(),
        "three are there and the last change may be one"
    );
    board.page(8, limited(9, false, &[(2, 9)]));
    assert!(!board.full());
}
