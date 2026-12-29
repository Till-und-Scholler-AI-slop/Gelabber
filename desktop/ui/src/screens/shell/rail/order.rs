//! Arranging the servers and folders on the rail (GEL-189, GEL-192; the
//! web's `components/railOrder.ts`): by dragging a tile, with
//! Strg/⌘+Umschalt+↑/↓ on a focused one, and from its menu.

use std::ops::Range;

use egui::{Context, Id, Pos2, Rect, Response, Ui, Vec2};
use gelabber_client::rank::Direction;
use gelabber_client::{Client, RailFolder, RailLayout, RailPlace};
use gelabber_i18n::shell;
use uuid::Uuid;

use super::Grid;
use super::folders::{self, Row};
use crate::screens::shell::arranging;
use crate::theme::{Theme, corner};

/// The rail's name for [`arranging`].
pub(super) const LIST: &str = "rail";

/// A tile the mouse carries.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drag {
    /// The server's or the folder's.
    pub id: Uuid,
    /// The tile's corner, seen from the pointer.
    pub grab: Vec2,
    /// Where it would go, over the list only.
    drop: Option<Drop>,
    /// The row the others make room before; `None` in its own place.
    gap: Option<usize>,
}

/// Where the rows stand, and which of them are carried.
pub(super) struct Places {
    heights: Vec<f32>,
    /// From the top of the first row.
    pub tops: Vec<f32>,
    /// The carried row, with a folder those of its servers.
    pub block: Range<usize>,
}

impl Places {
    /// The places of `rows`, which make room for the `carried` one.
    pub fn of(rows: &[Row], grid: Grid, carried: Option<Drag>) -> Self {
        let heights = vec![grid.height(); rows.len()];
        let at = carried.and_then(|drag| rows.iter().position(|row| row.id() == drag.id));
        let block = at.map_or(0..0, |at| {
            let inside = rows[at + 1..]
                .iter()
                .take_while(|row| {
                    matches!(row, Row::Server { folder, .. } if *folder == Some(rows[at].id()))
                })
                .count();
            at..at + 1 + inside
        });
        let gap = carried.and_then(|drag| drag.gap).unwrap_or(block.start);
        Self {
            tops: arranging::tops(&heights, block.clone(), gap.min(rows.len())),
            heights,
            block,
        }
    }

    /// How far down `y` is in rows, seen as if none was carried; `None` in
    /// the room for the carried one.
    fn row_at(&self, y: f32) -> Option<f32> {
        let (row, within) = arranging::row_at(&self.heights, &self.tops, self.block.clone(), y)?;
        let height = self.heights.get(row).copied().unwrap_or(1.0);
        Some(row as f32 + within / height)
    }
}

/// Where a carried tile goes: into the gap over the row `row`, or onto the
/// tile of that row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Drop {
    Gap { row: usize, place: RailPlace },
    IntoFolder { row: usize, folder: Uuid },
    OntoServer { row: usize, server: Uuid },
}

/// A tile's new place.
#[derive(Clone, Copy, Debug)]
pub(super) enum Move {
    Drop(Drop),
    Step(Direction),
}

fn drag_id() -> Id {
    Id::unique("rail-drag")
}

/// The tile let go in this frame, and where: the others have closed up by
/// the time its row is asked.
fn dropped_id() -> Id {
    Id::unique("rail-dropped")
}

/// The tile the mouse carries since the last frame.
pub(super) fn carried(ui: &Ui) -> Option<Drag> {
    ui.data_mut(|d| d.remove::<(Uuid, Drop)>(dropped_id()));
    let drag: Drag = ui.data(|d| d.get_temp(drag_id()))?;
    let Some(end) = arranging::carry_over(ui) else {
        return Some(drag);
    };
    ui.data_mut(|d| {
        d.remove::<Drag>(drag_id());
        if let (arranging::End::LetGo, Some(drop)) = (end, drag.drop) {
            d.insert_temp(dropped_id(), (drag.id, drop));
        }
    });
    None
}

/// Where the tile `id` goes when it is let go `y` rows under the top of the
/// first one. The middle half of a tile takes a server in: a folder adds it,
/// a server on the rail itself makes a folder of the two. The rest is the
/// gap beside it. Under a folder's last server the gap is two places: over
/// the line the last in the folder, under it the next on the rail.
fn drop_at(rows: &[Row], id: Uuid, y: f32) -> Drop {
    let gap = |row: usize, folder: Option<Uuid>, before: Option<Uuid>| Drop::Gap {
        row,
        place: RailPlace { folder, before },
    };
    let carried = rows.iter().find(|row| row.id() == id);
    if let Some(Row::Folder { .. }) = carried {
        let on_rail = |row: &Row| {
            !matches!(
                row,
                Row::Server {
                    folder: Some(_),
                    ..
                }
            )
        };
        let nearest = (0..=rows.len())
            .filter(|at| rows.get(*at).is_none_or(on_rail))
            .min_by(|a, b| (*a as f32 - y).abs().total_cmp(&(*b as f32 - y).abs()))
            .unwrap_or_default();
        return gap(nearest, None, rows.get(nearest).map(Row::id));
    }
    let at = y.max(0.0) as usize;
    let Some(row) = rows.get(at) else {
        return gap(rows.len(), None, None);
    };
    let within = y - at as f32;
    if within > 0.25 && within < 0.75 && row.id() != id {
        match row {
            Row::Folder { look, .. } => {
                let own = matches!(carried, Some(Row::Server { folder, .. })
                    if *folder == Some(look.id));
                if !own {
                    return Drop::IntoFolder {
                        row: at,
                        folder: look.id,
                    };
                }
            }
            Row::Server { id, folder: None } => {
                return Drop::OntoServer {
                    row: at,
                    server: *id,
                };
            }
            Row::Server { .. } => {}
        }
    }
    let (over, under) = match row {
        Row::Server { folder, .. } => (*folder, *folder),
        Row::Folder { look, open, .. } => (None, open.then_some(look.id)),
    };
    if within < 0.5 {
        return gap(at, over, Some(row.id()));
    }
    let next = rows.get(at + 1).filter(|next| {
        under.is_none() || matches!(next, Row::Server { folder, .. } if *folder == under)
    });
    gap(at + 1, under, next.map(Row::id))
}

/// The layout once the tile `id` is let go; `fresh` is the folder a server
/// dropped on another one makes.
fn dropped(layout: &RailLayout, id: Uuid, drop: Drop, fresh: RailFolder) -> RailLayout {
    match drop {
        Drop::Gap { place, .. } => layout.moved_to(id, place),
        Drop::IntoFolder { folder, .. } => layout.moved_to(id, last_in(folder)),
        Drop::OntoServer { server, .. } => layout.grouped(fresh, &[server, id]),
    }
}

fn last_in(folder: Uuid) -> RailPlace {
    RailPlace {
        folder: Some(folder),
        before: None,
    }
}

fn new_folder(name: Option<String>) -> RailFolder {
    RailFolder {
        id: Uuid::new_v4(),
        name,
        color: None,
    }
}

/// Lets the mouse carry the tile `id` over the list, whose visible part is
/// `list` and whose first row starts at `first`. The answer is where it was
/// let go.
pub(super) fn drag(
    ui: &Ui,
    response: &Response,
    id: Uuid,
    rows: &[Row],
    places: &Places,
    list: Rect,
    first: f32,
) -> Option<Drop> {
    let pointer = ui.ctx().pointer_latest_pos();
    let last = ui
        .data(|d| d.get_temp::<Drag>(drag_id()))
        .filter(|drag| drag.id == id);
    let drop = |at: Pos2| {
        if !list.contains(at) {
            return None;
        }
        match places.row_at(at.y - first) {
            Some(y) => Some(drop_at(rows, id, y)),
            // In the room it has: it still goes there.
            None => last.and_then(|drag| drag.drop),
        }
    };
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(at) = pointer
    {
        let grab = last
            .map(|drag| drag.grab)
            .or_else(|| {
                let origin = ui.input(|i| i.pointer.press_origin())?;
                Some(response.rect.min - origin)
            })
            .unwrap_or_default();
        let drop = drop(at);
        let gap = match drop {
            Some(Drop::Gap { row, .. }) => Some(row),
            // Over a tile that takes it in, the room stays where it was:
            // the tile would slip away under the pointer.
            Some(_) => last.and_then(|drag| drag.gap),
            None => None,
        };
        let drag = Drag {
            id,
            grab,
            drop,
            gap,
        };
        ui.data_mut(|d| d.insert_temp(drag_id(), drag));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        return None;
    }
    let let_go: Option<(Uuid, Drop)> = ui.data(|d| d.get_temp(dropped_id()));
    let_go.filter(|(of, _)| *of == id).map(|(_, drop)| drop)
}

/// Which open folder the carried tile would go into, between its servers.
pub(super) fn room_in(ui: &Ui) -> Option<Uuid> {
    match ui.data(|d| d.get_temp::<Drag>(drag_id()))?.drop? {
        Drop::Gap { place, .. } => place.folder,
        _ => None,
    }
}

/// A ring around the tile that would take the carried one in, and the
/// list's scroll while it is held at the list's edge. `tiles` are those of
/// the rows.
pub(super) fn mark(ui: &Ui, theme: &Theme, layout: &RailLayout, tiles: &[Rect], list: Rect) {
    let Some(Drag { id, drop, .. }) = ui.data(|d| d.get_temp(drag_id())) else {
        return;
    };
    let Some(drop) = drop else { return };
    let (row, radius) = match drop {
        Drop::IntoFolder { row, .. } => (Some(row), theme.radius.lg),
        Drop::OntoServer { row, .. } => (Some(row), theme.radius.lg * 2.2),
        Drop::Gap { .. } => (None, 0.0),
    };
    if let Some(tile) = row.and_then(|row| tiles.get(row))
        && dropped(layout, id, drop, new_folder(None)) != *layout
    {
        ui.painter().rect_stroke(
            tile.expand(2.0),
            corner(radius + 2.0),
            egui::Stroke::new(3.0, theme.c.text),
            egui::StrokeKind::Outside,
        );
    }
    arranging::scroll_at_edge(ui, list);
}

/// Arranges the rail as `change` has it, and says where the server or
/// folder `id` stands then; the list scrolls there. The answer is the new
/// layout, `None` where nothing changes.
fn arrange(
    ctx: &Context,
    client: &Client,
    id: Uuid,
    change: impl FnOnce(&RailLayout) -> RailLayout,
) -> Option<RailLayout> {
    let layout = client.arrange_rail(change)?;
    let beside = layout.siblings(id);
    let position = beside.iter().position(|other| *other == id)? + 1;
    let text = match layout.folder_of(id) {
        Some((look, _)) => {
            let label = folder_label(client, look.id).unwrap_or_default();
            shell::rail_folder_position(&label, position, beside.len())
        }
        None => shell::rail_position(position, beside.len()),
    };
    arranging::moved(ctx, LIST, id, text);
    Some(layout)
}

/// What the folder is called.
pub(in crate::screens::shell) fn folder_label(client: &Client, folder: Uuid) -> Option<String> {
    client.with_state(|s| {
        let layout = s.rail_layout();
        let (look, inside) = layout.folder(folder)?;
        let names: Vec<&str> = inside
            .iter()
            .filter_map(|id| s.server(*id))
            .map(|server| server.name.as_str())
            .collect();
        Some(folders::label(look, &names))
    })
}

pub(super) fn go(ctx: &Context, client: &Client, id: Uuid, to: Move) {
    arrange(ctx, client, id, |layout| match to {
        Move::Drop(drop) => dropped(layout, id, drop, new_folder(None)),
        Move::Step(direction) => layout.stepped(id, direction),
    });
}

/// Moves the server or folder `id` one step.
pub(in crate::screens::shell) fn step(
    ctx: &Context,
    client: &Client,
    id: Uuid,
    direction: Direction,
) {
    go(ctx, client, id, Move::Step(direction));
}

/// Puts the server into the folder, last; behind a closed one, the folder
/// takes the focus.
pub(in crate::screens::shell) fn add_to(
    ctx: &Context,
    client: &Client,
    server: Uuid,
    folder: Uuid,
) {
    let added = arrange(ctx, client, server, |layout| {
        layout.moved_to(server, last_in(folder))
    });
    let account = client.with_state(|s| s.me().map(|me| me.id));
    if added.is_some() && super::closed::of(ctx, account.unwrap_or_default()).contains(&folder) {
        ctx.memory_mut(|m| m.request_focus(folders::folder_item(folder)));
    }
}

pub(in crate::screens::shell) fn take_out(ctx: &Context, client: &Client, server: Uuid) {
    arrange(ctx, client, server, |layout| layout.taken_out(server));
}

/// Makes a folder of `servers`, where the first of them stood.
pub(super) fn group(ctx: &Context, client: &Client, name: Option<String>, servers: &[Uuid]) {
    if let Some(first) = servers.first() {
        arrange(ctx, client, *first, |layout| {
            layout.grouped(new_folder(name), servers)
        });
    }
}

/// The folder's servers in its place; the first of them takes the focus.
pub(in crate::screens::shell) fn ungroup(ctx: &Context, client: &Client, folder: Uuid) {
    let mut first = None;
    client.arrange_rail(|layout| {
        first = layout
            .folder(folder)
            .and_then(|(_, inside)| inside.first().copied());
        layout.ungrouped(folder)
    });
    if let Some(first) = first {
        ctx.memory_mut(|m| m.request_focus(folders::server_item(first)));
    }
}

/// Gives the folder the name or colour that `change` sets.
pub(in crate::screens::shell) fn relabel(
    client: &Client,
    folder: Uuid,
    change: impl FnOnce(&mut RailFolder),
) {
    client.arrange_rail(|layout| match layout.folder(folder) {
        Some((look, _)) => {
            let mut look = look.clone();
            change(&mut look);
            layout.relabelled(look)
        }
        None => layout.clone(),
    });
}

/// The server or folder moved in the last frame, to scroll to.
pub(super) fn follow(ui: &Ui) -> Option<Uuid> {
    arranging::follow(ui, LIST)
}

pub(super) fn announce(ui: &Ui, list: Rect) {
    arranging::announce(ui, LIST, list);
}

#[cfg(test)]
mod tests {
    use gelabber_client::RailItem;

    use super::*;

    fn id(letter: char) -> Uuid {
        Uuid::from_u128(letter as u128)
    }

    /// "a (b c) d" is a layout with the folder F of b and c; a second
    /// folder is G. A server's id is its letter.
    fn parse(text: &str) -> RailLayout {
        let mut names = ['F', 'G'].into_iter();
        let mut items = Vec::new();
        let mut inside: Option<Vec<Uuid>> = None;
        for letter in text.chars().filter(|c| *c != ' ') {
            match (letter, &mut inside) {
                ('(', _) => inside = Some(Vec::new()),
                (')', _) => {
                    let look = RailFolder {
                        id: id(names.next().expect("a name")),
                        ..new_folder(None)
                    };
                    let servers = inside.take().expect("an open folder");
                    items.push(RailItem::Folder(look, servers));
                }
                (letter, Some(inside)) => inside.push(id(letter)),
                (letter, None) => items.push(RailItem::Server(id(letter))),
            }
        }
        RailLayout(items)
    }

    fn print(layout: &RailLayout) -> String {
        let letter = |id: &Uuid| char::from(id.as_u128() as u8).to_string();
        let word = |item: &RailItem| match item {
            RailItem::Server(id) => letter(id),
            RailItem::Folder(_, inside) => {
                let inside: Vec<String> = inside.iter().map(letter).collect();
                format!("({})", inside.join(" "))
            }
        };
        layout.0.iter().map(word).collect::<Vec<_>>().join(" ")
    }

    /// The same as in the web's railLayout.test.ts.
    #[test]
    fn a_tile_goes_where_it_is_let_go() {
        let drop = |text: &str, what: char, y: f32, closed: &[Uuid]| {
            let layout = parse(text);
            let rows = folders::rows(layout.clone(), closed);
            let to = drop_at(&rows, id(what), y);
            print(&dropped(&layout, id(what), to, new_folder(None)))
        };
        for (from, what, y, to) in [
            // The gap beside a tile's edges.
            ("a b c", 'a', 1.9, "b a c"),
            ("a b c", 'c', 0.1, "c a b"),
            ("a b c", 'a', 7.0, "b c a"),
            ("a b c", 'c', -2.0, "c a b"),
            ("a b c", 'b', 1.5, "a b c"),
            // A folder on a server's middle, into one on a folder's.
            ("a b c", 'a', 2.5, "b (c a)"),
            ("a (b c) d", 'a', 1.5, "(b c a) d"),
            // Into an open folder between its servers, and out past them.
            // Rows: a F b c d.
            ("a (b c) d", 'a', 1.9, "(a b c) d"),
            ("a (b c) d", 'a', 2.5, "(b a c) d"),
            ("a (b c) d", 'a', 3.9, "(b c a) d"),
            ("a (b c) d", 'a', 4.1, "(b c) a d"),
            ("a (b c x)", 'b', 5.2, "a (c x) b"),
            ("a (b c) d", 'c', 0.1, "c a b d"),
            // A folder only beside servers and folders.
            // Rows: a F b c G d e.
            ("a (b c) (d e)", 'G', 1.6, "a (d e) (b c)"),
            ("a (b c) (d e)", 'G', 0.3, "(d e) a (b c)"),
            ("a (b c) (d e)", 'F', 6.5, "a (d e) (b c)"),
            ("a (b c) (d e)", 'F', 0.5, "(b c) a (d e)"),
        ] {
            assert_eq!(drop(from, what, y, &[]), to, "{what} at {y} in {from}");
        }
        let closed = [id('F')];
        assert_eq!(drop("a (b c) d", 'd', 1.5, &closed), "a (b c d)");
        assert_eq!(drop("a (b c) d", 'a', 1.9, &closed), "(b c) a d");
    }
}
