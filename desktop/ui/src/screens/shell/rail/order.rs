//! Arranging the servers and folders on the rail (GEL-189, GEL-192; the
//! web's `components/railOrder.ts`): by dragging a tile, with
//! Strg/⌘+Umschalt+↑/↓ on a focused one, and from its menu.

use egui::{Context, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Ui, Vec2, pos2};
use gelabber_client::rank::Direction;
use gelabber_client::{Client, RailFolder, RailLayout, RailPlace};
use gelabber_i18n::shell;
use uuid::Uuid;

use super::folders::{self, Row};
use super::{LIST_PAD, ROW, TILE, tile_at};
use crate::theme::{Theme, corner};

/// A tile held this close to the list's upper or lower edge scrolls it.
const EDGE: f32 = 24.0;
/// How fast, in points per second.
const EDGE_SPEED: f32 = 360.0;

/// A tile the mouse carries.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drag {
    /// The server's or the folder's.
    pub id: Uuid,
    /// The tile's corner, seen from the pointer.
    grab: Vec2,
    /// Where it would go, over the list only.
    drop: Option<Drop>,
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

/// The tile the mouse carries since the last frame. Esc puts it back, and
/// does nothing else then.
pub(super) fn carried(ui: &Ui) -> Option<Drag> {
    let drag: Drag = ui.data(|d| d.get_temp(drag_id()))?;
    let over =
        ui.input_mut(|i| !i.pointer.any_down() || i.consume_key(Modifiers::NONE, Key::Escape));
    if over {
        ui.data_mut(|d| d.remove::<Drag>(drag_id()));
        return None;
    }
    Some(drag)
}

/// Whether the pointer is a finger, which scrolls the list instead of
/// moving a tile.
pub(super) fn by_finger(ui: &Ui) -> bool {
    let id = Id::unique("rail-finger");
    let (touch, pressed) = ui.input(|i| (i.any_touches(), i.pointer.any_pressed()));
    ui.data_mut(|d| {
        let finger = d.get_temp_mut_or_default::<bool>(id);
        *finger = touch || (*finger && !pressed);
        *finger
    })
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
/// `list` and whose content starts at `top`. The answer is where it was let
/// go.
pub(super) fn drag(
    ui: &Ui,
    response: &Response,
    id: Uuid,
    rows: &[Row],
    list: Rect,
    top: f32,
) -> Option<Drop> {
    let pointer = ui.ctx().pointer_latest_pos();
    let first = top + LIST_PAD - (ROW - TILE) / 2.0;
    let drop = |at: Pos2| {
        list.contains(at)
            .then(|| drop_at(rows, id, (at.y - first) / ROW))
    };
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(at) = pointer
    {
        let grab = ui
            .data(|d| d.get_temp::<Drag>(drag_id()))
            .filter(|drag| drag.id == id)
            .map(|drag| drag.grab)
            .or_else(|| {
                let origin = ui.input(|i| i.pointer.press_origin())?;
                Some(response.rect.min - origin)
            })
            .unwrap_or_default();
        let drag = Drag {
            id,
            grab,
            drop: drop(at),
        };
        ui.data_mut(|d| d.insert_temp(drag_id(), drag));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        return None;
    }
    // After Esc the button is still down.
    let let_go = response.drag_stopped_by(egui::PointerButton::Primary);
    pointer.filter(|_| let_go).and_then(drop)
}

/// Where the carried tile would go, as a line in the gap or a ring around
/// the tile that takes it in, and the list's scroll while it is held at the
/// list's edge.
pub(super) fn mark(ui: &Ui, theme: &Theme, layout: &RailLayout, list: Rect, area: Rect) {
    let Some(Drag { id, drop, .. }) = ui.data(|d| d.get_temp(drag_id())) else {
        return;
    };
    let Some(drop) = drop else { return };
    if dropped(layout, id, drop, new_folder(None)) != *layout {
        let accent = theme.c.accent;
        match drop {
            Drop::Gap { row, place } => {
                let y = area.top() + LIST_PAD - (ROW - TILE) / 2.0 + ROW * row as f32;
                // Wider than the tile, whose carried copy lies over it; in a
                // folder within its panel.
                let width = TILE + if place.folder.is_some() { 0.0 } else { 16.0 };
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        pos2(area.left() + 10.0 + TILE / 2.0, y),
                        Vec2::new(width, 3.0),
                    ),
                    corner(2.0),
                    accent,
                );
            }
            Drop::IntoFolder { row, .. } | Drop::OntoServer { row, .. } => {
                let radius = match drop {
                    Drop::IntoFolder { .. } => theme.radius.lg,
                    _ => theme.radius.lg * 2.2,
                };
                ui.painter().rect_stroke(
                    tile_at(area, row).expand(2.0),
                    corner(radius + 2.0),
                    egui::Stroke::new(3.0, accent),
                    egui::StrokeKind::Outside,
                );
            }
        }
    }
    let Some(at) = ui.ctx().pointer_latest_pos() else {
        return;
    };
    let way = if at.y < list.top() + EDGE {
        1.0
    } else if at.y > list.bottom() - EDGE {
        -1.0
    } else {
        return;
    };
    let step = EDGE_SPEED * ui.input(|i| i.stable_dt).min(0.1);
    ui.scroll_with_delta_animation(
        Vec2::new(0.0, way * step),
        egui::style::ScrollAnimation::none(),
    );
    ui.ctx().request_repaint();
}

/// Where the carried tile is drawn, and what draws it over everything.
pub(super) fn carried_ui(ui: &mut Ui, drag: Drag) -> Option<(Ui, Rect)> {
    let at = ui.ctx().pointer_latest_pos()?;
    let tile = Rect::from_min_size(at + drag.grab, Vec2::splat(TILE));
    let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("rail-carried"));
    let mut over = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(tile));
    over.set_clip_rect(ui.ctx().content_rect());
    over.set_opacity(0.8);
    Some((over, tile))
}

/// Strg/⌘+Umschalt+↑ or ↓ on the focused tile.
pub(super) fn key(ui: &Ui, response: &Response) -> Option<Direction> {
    if !response.has_focus() {
        return None;
    }
    ui.input_mut(|i| {
        // `consume_key` ignores Alt, with which the keys change channels.
        if i.modifiers.alt {
            return None;
        }
        let mut pressed = |key| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, key);
        if pressed(Key::ArrowUp) {
            Some(Direction::Up)
        } else if pressed(Key::ArrowDown) {
            Some(Direction::Down)
        } else {
            None
        }
    })
}

/// The last move: what a screen reader hears of it.
#[derive(Clone, Debug, Default)]
struct Moved {
    /// Counted, so the same place is said again for another server.
    moves: u64,
    text: String,
}

fn moved_id() -> Id {
    Id::unique("rail-moved")
}

fn follow_id() -> Id {
    Id::unique("rail-follow")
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
    ctx.data_mut(|d| {
        d.insert_temp(follow_id(), id);
        let moved = d.get_temp_mut_or_default::<Moved>(moved_id());
        moved.moves += 1;
        moved.text = text;
    });
    ctx.request_repaint();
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
    ui.data_mut(|d| d.remove_temp(follow_id()))
}

/// "Position 3 von 8", read out once per move.
pub(super) fn announce(ui: &Ui, list: Rect) {
    let Some(moved): Option<Moved> = ui.data(|d| d.get_temp(moved_id())) else {
        return;
    };
    let said = ui.interact(
        Rect::from_min_size(list.min, Vec2::ZERO),
        moved_id().with(moved.moves),
        Sense::hover(),
    );
    crate::widgets::announce(&said, egui::Role::Status, &moved.text);
    ui.ctx().accesskit_node_builder(said.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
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
