//! One stage for a voice channel, with one place per person: where each
//! place and each picture goes, and what this device chose for the call.
//! People fill the stage; a Live, a chosen camera or the whiteboard takes
//! the wall, and the places become a row in front of it. Without pictures
//! the people may sit on seats around a table instead (Raum, GEL-205).

use egui::{Context, Id, Rect, Vec2, pos2, vec2};
use uuid::Uuid;

/// `StageKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Live,
    Camera,
}

/// A picture's id, `{user}-s` or `{user}-v` on the web.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PicId {
    pub user: Uuid,
    pub kind: Kind,
}

/// What hangs on the wall, large.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Front {
    Picture(PicId),
    Board,
}

/// A place in the room view, in px from the stage's top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl StageRect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// The rect on screen for a stage whose top left is `origin`.
    pub fn on(self, origin: egui::Pos2) -> egui::Rect {
        egui::Rect::from_min_size(
            origin + egui::vec2(self.x as f32, self.y as f32),
            egui::vec2(self.w as f32, self.h as f32),
        )
    }
}

pub const WIDE: f32 = 16.0 / 9.0;
/// Nobody at the edge of a camera's picture is cut off: a place is never
/// narrower than 4:3. A circle has no such limit.
const PLACE_ASPECT: (f32, f32) = (4.0 / 3.0, WIDE);
const CIRCLE_ASPECT: (f32, f32) = (1.0, WIDE);
pub const GAP: f32 = 12.0;
/// Smaller than this the places keep their size and the stage scrolls.
const PLACE_MIN: Vec2 = vec2(128.0, 96.0);
const CIRCLE_MIN: Vec2 = vec2(84.0, 84.0);
/// The row of places in front of the wall.
pub const ROW: (f32, f32) = (72.0, 120.0);
const ROW_SHARE: f32 = 0.2;
/// The small pictures beside the wall.
const SMALL: (f32, f32) = (128.0, 240.0);
const SMALL_SHARE: f32 = 0.2;
/// Narrower than this the small pictures stand in the row.
const NARROW: f32 = 640.0;
/// "Mitglieder anrufen" after the last place.
pub const PLUS: f32 = 44.0;
/// Overlaid controls hide after this long without a pointer or key.
pub const CONTROLS_IDLE: f64 = 3.0;
/// No picture yet: a spinner after this, then the news that none arrives.
pub const FRAME_LOADING: f64 = 0.3;
pub const FRAME_STALLED: f64 = 8.0;

/// JavaScript's `Math.round` (halves towards +∞).
fn js_round(v: f64) -> i32 {
    (v + 0.5).floor() as i32
}

/// What there is to show on the stage.
#[derive(Clone, Debug, Default)]
pub struct Cast {
    /// Something on the wall, and whether it is the whiteboard, which takes
    /// all the room there is instead of 16:9.
    pub wall: Option<bool>,
    /// Pictures that are not on the wall: Lives, and a whiteboard put back.
    pub small: usize,
    /// The people; true where the place holds a camera's picture.
    pub places: Vec<bool>,
    /// "Mitglieder anrufen" follows the last place.
    pub plus: bool,
    /// "Alle gleich groß": no wall.
    pub even: bool,
}

/// Which way the places run on where they have no room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scroll {
    No,
    /// The whole stage, this high.
    Down(f32),
    /// The row of places, this wide.
    Along(f32),
}

/// Where everything goes, in points from the stage's top left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub wall: Option<Rect>,
    pub small: Vec<Rect>,
    /// How many of `small`, the last ones, stand in the row and scroll with
    /// it.
    pub small_in_row: usize,
    pub places: Vec<Rect>,
    pub plus: Option<Rect>,
    /// The places are the row in front of the wall.
    pub row: Option<Rect>,
    pub scroll: Scroll,
}

/// The places as a grid of tiles of one size, as large as they fit, a
/// short last row in the middle.
#[derive(Clone, Copy)]
struct Grid {
    size: Vec2,
    columns: usize,
    rows: usize,
}

/// Without a picture the places keep together: this large at most.
const CIRCLES_MAX: Vec2 = vec2(220.0, 200.0);

/// The places of `cameras`, each with a camera or without. Up to half with
/// one keep the rows they have without, so that a first picture comes up
/// where its person is; more pictures get the rows that make them large.
fn people_grid(cameras: &[bool], room: Vec2) -> Grid {
    let count = cameras.len();
    let circles = grid(count, room, CIRCLE_ASPECT, CIRCLE_MIN, CIRCLES_MAX);
    let on = cameras.iter().filter(|camera| **camera).count();
    if on == 0 {
        return circles;
    }
    let area = |grid: &Grid| {
        let picture = picture_in(grid.size);
        picture.x * picture.y
    };
    let large = grid(count, room, PLACE_ASPECT, PLACE_MIN, Vec2::INFINITY);
    let wider = in_columns(count, circles.columns, room, CIRCLE_ASPECT);
    std::iter::once(circles)
        .chain(wider)
        .filter(|kept| 2 * on <= count && picture_in(kept.size).x >= PLACE_MIN.x)
        .find(|kept| area(kept) >= KEPT_ROWS * area(&large))
        .unwrap_or(large)
}

/// The rows are kept while the pictures have at least this share of the
/// size other rows would give them.
const KEPT_ROWS: f32 = 0.5;

/// A camera's picture in a place of `size`: between 4:3 and 16:9.
fn picture_in(size: Vec2) -> Vec2 {
    let width = size.x.min(size.y * PLACE_ASPECT.1);
    vec2(width, size.y.min(width / PLACE_ASPECT.0)).floor()
}

/// `count` places in `columns`, as large as `room` allows.
fn in_columns(count: usize, columns: usize, room: Vec2, aspect: (f32, f32)) -> Option<Grid> {
    let rows = count.div_ceil(columns);
    let cell = (room - GAP * vec2(columns as f32 - 1.0, rows as f32 - 1.0))
        / vec2(columns as f32, rows as f32);
    if cell.x <= 0.0 || cell.y <= 0.0 {
        return None;
    }
    let width = cell.x.min(cell.y * aspect.1);
    Some(Grid {
        size: vec2(width, cell.y.min(width / aspect.0)).floor(),
        columns,
        rows,
    })
}

/// The share of the largest size that is enough for longer rows.
const ENOUGH: f32 = 0.7;

/// As large as `room` and `most` allow, but rather in longer rows than a
/// little larger. Circles leave nobody alone in the last row for it.
fn grid(count: usize, room: Vec2, aspect: (f32, f32), least: Vec2, most: Vec2) -> Grid {
    let count = count.max(1);
    let area = |grid: &Grid| grid.size.x * grid.size.y;
    let fits = (1..=count).filter_map(|columns| {
        let fit = in_columns(count, columns, room, aspect)?;
        Some(Grid {
            size: fit.size.min(most),
            ..fit
        })
    });
    let fits: Vec<Grid> = fits.collect();
    let largest = fits.iter().map(area).fold(0.0, f32::max);
    let circles = most.is_finite();
    let whole = |grid: &&Grid| {
        let last = count - (grid.rows - 1) * grid.columns;
        !circles || 2 * last >= grid.columns
    };
    let good = |grid: &&Grid| area(grid) >= ENOUGH * largest;
    let mut best = fits.iter().rev().filter(good).find(whole).copied();
    best = best.or_else(|| {
        fits.iter()
            .rev()
            .find(|grid| area(grid) >= largest)
            .copied()
    });
    let mut best = best.unwrap_or(Grid {
        size: Vec2::ZERO,
        columns: 1,
        rows: count,
    });
    if best.size.x < least.x || best.size.y < least.y {
        let columns = (((room.x + GAP) / (least.x + GAP)) as usize).clamp(1, count);
        let width = ((room.x - GAP * (columns as f32 - 1.0)) / columns as f32).floor();
        best = Grid {
            size: vec2(
                width,
                (width / aspect.0)
                    .max(least.y)
                    .min(room.y.max(least.y))
                    .floor(),
            ),
            columns,
            rows: count.div_ceil(columns),
        };
    }
    best
}

/// `count` tiles in the grid that `fit` finds for the room, and the plus
/// after the last one, in `area`; the height they take.
fn tiles(
    count: usize,
    area: Rect,
    plus: bool,
    fit: impl FnOnce(Vec2) -> Grid,
) -> (Vec<Rect>, Option<Rect>, f32) {
    let after = if plus { GAP + PLUS } else { 0.0 };
    let room = vec2((area.width() - after).max(1.0), area.height());
    let fit = fit(room);
    let height = fit.rows as f32 * (fit.size.y + GAP) - GAP;
    let top = area.top() + ((area.height() - height) / 2.0).max(0.0).round();
    // The rows are centred without the plus, which then stands beside them;
    // only full rows make room for it.
    let width = |tiles: usize| tiles as f32 * (fit.size.x + GAP) - GAP;
    let full = count > 0 && count.is_multiple_of(fit.columns);
    let centre = |tiles: usize| ((area.width() - width(tiles)) / 2.0).max(0.0).round();
    let shift = if full {
        let end = centre(fit.columns) + width(fit.columns) + after;
        (end - area.width()).max(0.0)
    } else {
        0.0
    };
    let mut last = None;
    let places: Vec<Rect> = (0..count)
        .map(|i| {
            let row = i / fit.columns;
            let in_row = fit.columns.min(count - row * fit.columns);
            let left = area.left() + (centre(in_row) - shift).max(0.0);
            let at = pos2(
                left + (i % fit.columns) as f32 * (fit.size.x + GAP),
                top + row as f32 * (fit.size.y + GAP),
            );
            let rect = Rect::from_min_size(at, fit.size);
            last = Some(rect);
            rect
        })
        .collect();
    let plus = last.filter(|_| plus).map(|last: Rect| {
        Rect::from_center_size(
            pos2(last.right() + GAP + PLUS / 2.0, last.center().y),
            Vec2::splat(PLUS),
        )
    });
    (places, plus, height)
}

/// How high the row is and how wide a person without a picture in it: it
/// gets lower before its places scroll. Where they do, the last one in
/// sight is cut in the middle, which says that there are more. `small` of
/// the small pictures stand in it before the people.
fn row_size(size: Vec2, cast: &Cast, small: usize) -> (f32, f32) {
    let places = || std::iter::repeat_n(&true, small).chain(&cast.places);
    let most = (size.y * ROW_SHARE).clamp(ROW.0, ROW.1).floor();
    let heights = (ROW.0 as i32..=most as i32).map(|height| height as f32);
    let fits = |height: &f32| {
        let widths = places().map(|camera| place_width((*height, CIRCLE_MIN.x), *camera));
        let plus = if cast.plus { PLUS } else { -GAP };
        widths.map(|width| width + GAP).sum::<f32>() + plus <= size.x
    };
    if let Some(height) = heights.rev().find(fits) {
        return (height, CIRCLE_MIN.x);
    }
    let cut = |row: &(f32, f32)| {
        let mut x = 0.0;
        places().any(|camera| {
            let width = place_width(*row, *camera);
            let seen = (size.x - x) / width;
            x += width + GAP;
            // A circle stands in the middle of its place.
            let least = if *camera { 0.35 } else { 0.5 };
            (least..=0.75).contains(&seen)
        })
    };
    // A little higher than its share it may get for that, after its places
    // got narrower.
    let heights = ROW.0 as i32..=(most as i32).max(90);
    let widths = (ROW.0 as i32..=CIRCLE_MIN.x as i32).rev();
    heights
        .flat_map(|height| {
            widths
                .clone()
                .map(move |width| (height as f32, width as f32))
        })
        .find(cut)
        .unwrap_or((ROW.0, CIRCLE_MIN.x))
}

/// How wide a place is in a row so high, where a person without a picture
/// is `row.1` wide or, in a high one, as wide as high.
fn place_width(row: (f32, f32), camera: bool) -> f32 {
    if camera {
        (row.0 * WIDE).max(SMALL.0).floor()
    } else {
        row.0.max(row.1)
    }
}

/// Lays `cast` out on a stage of `size`.
pub fn plan(size: Vec2, cast: &Cast) -> Plan {
    let size = size.max(vec2(1.0, 1.0)).floor();
    let area = Rect::from_min_size(egui::Pos2::ZERO, size);
    if cast.even {
        // Pictures first, then the people, in one grid.
        let pictures = usize::from(cast.wall.is_some()) + cast.small;
        let count = pictures + cast.places.len();
        let (mut all, plus, height) = tiles(count, area, cast.plus, |room| {
            grid(count, room, (WIDE, WIDE), PLACE_MIN, Vec2::INFINITY)
        });
        let places = all.split_off(pictures);
        let wall = cast.wall.map(|_| all.remove(0));
        return Plan {
            wall,
            small: all,
            small_in_row: 0,
            places,
            plus,
            row: None,
            scroll: if height > size.y {
                Scroll::Down(height)
            } else {
                Scroll::No
            },
        };
    }
    let narrow = size.x < NARROW;
    let column = (size.x * SMALL_SHARE).clamp(SMALL.0, SMALL.1).floor();
    let Some(board) = cast.wall else {
        // The own Live beside the people, above them where it is narrow.
        let mut room = area;
        let mut small = Vec::new();
        if cast.small > 0 {
            let width = if narrow {
                SMALL
                    .0
                    .min((size.x - GAP * (cast.small as f32 - 1.0)) / cast.small as f32)
            } else {
                column
            };
            let one = vec2(width, width / WIDE).floor();
            for i in 0..cast.small {
                let i = i as f32;
                let at = if narrow {
                    let all = cast.small as f32 * (one.x + GAP) - GAP;
                    pos2(((size.x - all) / 2.0).round() + i * (one.x + GAP), 0.0)
                } else {
                    pos2(size.x - one.x, i * (one.y + GAP))
                };
                small.push(Rect::from_min_size(at, one));
            }
            if narrow {
                room.min.y += one.y + GAP;
            } else {
                room.max.x -= one.x + GAP;
            }
        }
        let people = |area: Rect| {
            tiles(cast.places.len(), area, cast.plus, |room| {
                people_grid(&cast.places, room)
            })
        };
        // Whoever goes live moves nobody where the corner is free.
        let (mut places, plus, height) = Some(people(area))
            .filter(|(places, plus, height)| {
                let mut taken = places.iter().chain(plus);
                *height <= size.y
                    && taken.all(|at| small.iter().all(|small| !small.intersects(*at)))
            })
            .inspect(|_| room = area)
            .unwrap_or_else(|| people(room));
        for (place, _) in places.iter_mut().zip(&cast.places).filter(|(_, on)| **on) {
            *place = Rect::from_center_size(place.center(), picture_in(place.size()));
        }
        let whole = room.top() + height;
        return Plan {
            wall: None,
            small,
            small_in_row: 0,
            places,
            plus,
            row: None,
            scroll: if whole > size.y {
                Scroll::Down(whole)
            } else {
                Scroll::No
            },
        };
    };

    let has_row = !cast.places.is_empty() || cast.plus || (narrow && cast.small > 0);
    let over = |row: (f32, f32)| {
        let below = if has_row { row.0 + GAP } else { 0.0 };
        (size.y - below).max(1.0)
    };
    // How many small pictures stand beside the wall and how wide, smaller
    // before one goes into the row.
    let beside_wall = |above: f32| {
        if narrow || cast.small == 0 {
            return (0, column);
        }
        let high = |width: f32| (width / WIDE).floor() + GAP;
        let fits = |width: f32| ((above + GAP) / high(width)) as usize;
        let mut width = column;
        if fits(width) < cast.small {
            width = (((above + GAP) / cast.small as f32 - GAP) * WIDE)
                .clamp(SMALL.0, column)
                .floor();
        }
        (fits(width).min(cast.small), width)
    };
    let mut row = row_size(size, cast, 0);
    let in_row = cast.small - beside_wall(over(row)).0;
    if in_row > 0 {
        row = row_size(size, cast, in_row);
    }
    let row_h = row.0;
    let above = over(row);
    let (in_column, small_w) = beside_wall(above);
    let beside = if in_column > 0 { small_w + GAP } else { 0.0 };
    let room = vec2(size.x - beside, above);
    let wall = if board {
        room
    } else {
        let width = room.x.min(room.y * WIDE);
        vec2(width, width / WIDE).floor()
    };
    let left = ((size.x - wall.x - beside) / 2.0).round();
    let top = ((above - wall.y) / 2.0).round();
    let wall = Rect::from_min_size(pos2(left, top), wall);
    let one = vec2(small_w, small_w / WIDE).floor();
    let column_h = in_column as f32 * (one.y + GAP) - GAP;
    let first = top.min(((above - column_h) / 2.0).max(0.0)).round();
    let mut small: Vec<Rect> = (0..in_column)
        .map(|i| {
            let at = pos2(wall.right() + GAP, first + i as f32 * (one.y + GAP));
            Rect::from_min_size(at, one)
        })
        .collect();

    // The row: what is left of the small pictures, the people, the plus.
    let y = size.y - row_h;
    let small_in_row = cast.small - in_column;
    let widths = std::iter::repeat_n(place_width(row, true), small_in_row)
        .chain(cast.places.iter().map(|camera| place_width(row, *camera)))
        .chain(cast.plus.then_some(PLUS));
    let widths: Vec<f32> = widths.collect();
    let whole = widths.iter().sum::<f32>() + GAP * (widths.len() as f32 - 1.0).max(0.0);
    let mut x = ((size.x - whole) / 2.0).max(0.0).round();
    let mut rects: Vec<Rect> = widths
        .iter()
        .map(|width| {
            let rect = Rect::from_min_size(pos2(x, y), vec2(*width, row_h));
            x += width + GAP;
            rect
        })
        .collect();
    let plus = cast.plus.then(|| rects.pop()).flatten();
    let plus = plus.map(|at| Rect::from_center_size(at.center(), Vec2::splat(PLUS)));
    let places = rects.split_off(small_in_row);
    small.extend(rects);
    Plan {
        wall: Some(wall),
        small,
        small_in_row,
        places,
        plus,
        row: has_row.then(|| Rect::from_min_size(pos2(0.0, y), vec2(size.x, row_h))),
        scroll: if whole > size.x {
            Scroll::Along(whole)
        } else {
            Scroll::No
        },
    }
}

/// The stage of someone who is alone: their own place, large, and under it
/// whoever could come.
#[derive(Clone, Debug, PartialEq)]
pub struct Alone {
    pub own: Rect,
    /// As many as fit; none where the own place would get too small.
    pub guests: Vec<Rect>,
    pub plus: Option<Rect>,
    /// The foot, for "Link kopieren".
    pub link: Option<Rect>,
}

/// The place of someone who could come: a circle, the name and "Anrufen".
const GUEST: Vec2 = vec2(104.0, 104.0);
const LINK: f32 = 32.0;
/// The own place keeps at least this height before the guests get theirs.
const OWN_MIN: f32 = 132.0;

/// Lays out [`Alone`] on a stage of `size`, for `guests` people who could
/// come.
pub fn alone(size: Vec2, guests: usize, plus: bool, link: bool) -> Alone {
    let size = size.max(vec2(1.0, 1.0)).floor();
    let link_h = if link { LINK + GAP } else { 0.0 };
    let mut room = size.y - link_h;
    let after = if plus { GAP + PLUS } else { 0.0 };
    let fit = ((size.x - after + GAP) / (GUEST.x + GAP)).max(0.0) as usize;
    let count = if room >= OWN_MIN + 2.0 * GAP + GUEST.y {
        guests.min(fit)
    } else {
        0
    };
    // The own circle, its guests and the link keep together in the middle.
    let row = if count > 0 { GUEST.y + 2.0 * GAP } else { 0.0 };
    let own_h = (room - row).min(240.0);
    let top = ((room - row - own_h) / 2.0).max(0.0).round();
    room = top + own_h + row;
    let wide = size.x - if count == 0 { 2.0 * after } else { 0.0 };
    let own = Rect::from_min_size(
        pos2(((size.x - wide.min(320.0)) / 2.0).round(), top),
        vec2(wide.min(320.0), own_h),
    );
    let whole = count as f32 * (GUEST.x + GAP) - GAP + after;
    let left = ((size.x - whole) / 2.0).round();
    let guests: Vec<Rect> = (0..count)
        .map(|i| {
            let x = left + i as f32 * (GUEST.x + GAP);
            Rect::from_min_size(pos2(x, own.bottom() + 2.0 * GAP), GUEST)
        })
        .collect();
    let plus = plus.then(|| {
        let at = match guests.last() {
            Some(last) => pos2(last.right() + GAP + PLUS / 2.0, circle(*last).center().y),
            None => {
                let own = circle(own);
                pos2(own.right() + 2.0 * GAP + PLUS / 2.0, own.center().y)
            }
        };
        Rect::from_center_size(at, Vec2::splat(PLUS))
    });
    let link = link.then(|| {
        let y = (room + GAP).min(size.y - LINK);
        Rect::from_min_size(pos2(0.0, y), vec2(size.x, LINK))
    });
    Alone {
        own,
        guests,
        plus,
        link,
    }
}

/// The circle of someone at a place of this size, over their name.
pub fn circle(place: Rect) -> Rect {
    let name = NAME;
    let room = (place.height() - name).min(place.width());
    let diameter = if place.height() <= ROW.1 {
        room - 8.0
    } else {
        room * 0.62
    };
    let diameter = diameter.clamp(32.0, 144.0).round();
    let top = (place.center().y - (diameter + name) / 2.0).round();
    Rect::from_min_size(
        pos2((place.center().x - diameter / 2.0).round(), top),
        Vec2::splat(diameter),
    )
}

/// The name under the circle, with the space between them.
pub const NAME: f32 = 26.0;

/// What hangs on the wall: what was chosen while it is there, else the
/// first Live of someone else that plays here, else the first of theirs.
/// Neither the own Live nor a camera goes there by itself.
pub fn front(
    chosen: Option<Front>,
    board: bool,
    lives: &[(PicId, bool)],
    cameras: &[PicId],
    me: Option<Uuid>,
) -> Option<Front> {
    let there = |front: &Front| match front {
        Front::Board => board,
        Front::Picture(id) => lives.iter().any(|(live, _)| live == id) || cameras.contains(id),
    };
    let others = || lives.iter().filter(|(id, _)| Some(id.user) != me);
    chosen
        .filter(there)
        .or_else(|| {
            others()
                .find(|(_, plays)| *plays)
                .map(|(id, _)| Front::Picture(*id))
        })
        .or_else(|| others().next().map(|(id, _)| Front::Picture(*id)))
}

/// `ROOM_ROW`: twelve seats around the table, and behind them a second row
/// of twelve. The server gives everyone their seat.
pub const ROOM_ROW: usize = 12;
pub const ROOM_SEATS: usize = 2 * ROOM_ROW;

/// `roomSeats`: which of `people`, given by their seats, sits where; `None`
/// for a free one. The second row is there when the first is too small for
/// everyone, or someone sits in it. `None` altogether where the room cannot
/// show everyone: more people than seats, or someone without one.
pub fn room_seats(people: &[Option<u8>]) -> Option<Vec<Option<usize>>> {
    let last = people.iter().copied().map(|seat| seat.map(usize::from));
    let last = last.collect::<Option<Vec<_>>>()?.into_iter().max()?;
    let last = last.max(people.len() - 1);
    if last >= ROOM_SEATS {
        return None;
    }
    let mut seats = vec![
        None;
        if last < ROOM_ROW {
            ROOM_ROW
        } else {
            ROOM_SEATS
        }
    ];
    for (person, seat) in people.iter().enumerate() {
        if seats[usize::from((*seat)?)].replace(person).is_some() {
            return None;
        }
    }
    Some(seats)
}

/// `ROOM_SEAT`: a seat is at most this many pixels either way. Smaller than
/// the minimum the names do not fit any more, and the seats become a list.
const SEAT_MIN: i32 = 84;
const SEAT_MAX: i32 = 148;
const SEAT_GAP: i32 = 8;
/// `ROOM_BOW`: how much the ends of a row come forward around the table, of
/// a seat.
const ROOM_BOW: f64 = 0.16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomRects {
    pub table: StageRect,
    pub seats: Vec<StageRect>,
}

/// `roomRects`: where the `seats` (one row or two) and the table are, both
/// rows numbered clockwise from the top centre. `None` when the stage is too
/// small for them.
pub fn room_rects(seats: usize, width: i32, height: i32) -> Option<RoomRects> {
    let gap = SEAT_GAP;
    let rows = if seats > ROOM_ROW { 5 } else { 3 };
    let w = SEAT_MAX.min((width - 6 * gap).div_euclid(7));
    let h = SEAT_MAX.min((height - (rows - 1) * gap).div_euclid(rows));
    if w < SEAT_MIN || h < SEAT_MIN {
        return None;
    }
    let half = |v: i32| js_round(f64::from(v) / 2.0);
    let left = half(width - 7 * w - 6 * gap);
    let top = half(height - rows * h - (rows - 1) * gap);
    let middle = (rows - 1) / 2;
    let bow = js_round(f64::from(h) * ROOM_BOW);
    // `reach`: how far from the centre the row's ends are.
    let at = |column: f64, row: i32, reach: f64| {
        let forward = f64::from((middle - row).signum() * bow) * ((column - 3.0) / reach).powi(2);
        StageRect::new(
            left + js_round(column * f64::from(w + gap)),
            top + row * (h + gap) + js_round(forward),
            w,
            h,
        )
    };
    let mut places = Vec::with_capacity(ROOM_SEATS);
    places.extend([3.0, 4.0, 5.0].map(|column| at(column, middle - 1, 2.0)));
    places.push(at(6.0, middle, 3.0));
    places.extend([5.0, 4.0, 3.0, 2.0, 1.0].map(|column| at(column, middle + 1, 2.0)));
    places.push(at(0.0, middle, 3.0));
    places.extend([1.0, 2.0].map(|column| at(column, middle - 1, 2.0)));
    if rows > 3 {
        places.extend([3.5, 4.5, 5.5].map(|column| at(column, 0, 2.5)));
        places.extend([5.5, 4.5, 3.5, 2.5, 1.5, 0.5].map(|column| at(column, 4, 2.5)));
        places.extend([0.5, 1.5, 2.5].map(|column| at(column, 0, 2.5)));
    }
    let ends = js_round(f64::from(w) / 4.0);
    Some(RoomRects {
        table: StageRect::new(
            left + w + gap + ends,
            top + middle * (h + gap) + bow,
            5 * w + 4 * gap - 2 * ends,
            h - 2 * bow,
        ),
        seats: places,
    })
}

/// `seatAvatar`: the avatar on a seat this high.
pub fn seat_avatar(height: f32) -> f32 {
    (js_round(f64::from(height) * 0.42) as f32).clamp(36.0, 64.0)
}

/// The stage's choices for one call: they last for the call, also when its
/// page is left and opened again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Choices {
    /// `serverId/channelId` of the call the choices belong to.
    pub call: Option<(Uuid, Uuid)>,
    /// "Alle gleich groß".
    pub even: bool,
    /// Raum was picked for the time without pictures (GEL-205). It outlasts
    /// the pictures in between.
    pub room: bool,
    /// What was put on the wall.
    pub front: Option<Front>,
    /// The whiteboard is on the stage, on the wall or small beside it.
    pub board: bool,
    /// The call seen last frame: a call that ends takes its choices along.
    joined: Option<(Uuid, Uuid)>,
    /// The controls over the full screen stay awake until this time.
    pub awake_until: f64,
}

fn choices_id() -> Id {
    Id::unique("gelabber-stage-choices")
}

fn load(ctx: &Context) -> Choices {
    ctx.data(|d| d.get_temp(choices_id())).unwrap_or_default()
}

fn store(ctx: &Context, choices: Choices) {
    ctx.data_mut(|d| d.insert_temp(choices_id(), choices));
}

/// The choices of another call than `call` are not its own.
fn of_call(all: Choices, call: (Uuid, Uuid)) -> Choices {
    if all.call == Some(call) {
        return all;
    }
    Choices {
        joined: all.joined,
        awake_until: all.awake_until,
        ..Choices::default()
    }
}

/// This call's choices (`choicesFor`), after dropping those of a call that
/// ended or moved since the last frame.
pub fn choices(ctx: &Context, call: (Uuid, Uuid), joined: Option<(Uuid, Uuid)>) -> Choices {
    of_call(sync(ctx, joined), call)
}

/// Follows the running call: its end or a move resets the choices.
pub fn sync(ctx: &Context, joined: Option<(Uuid, Uuid)>) -> Choices {
    let mut all = load(ctx);
    if all.joined.is_some() && all.joined != joined {
        all = Choices::default();
    }
    all.joined = joined;
    store(ctx, all);
    all
}

/// Changes the choices of `call`, after dropping another one's.
fn change(ctx: &Context, call: (Uuid, Uuid), change: impl FnOnce(&mut Choices)) {
    let mut all = of_call(load(ctx), call);
    all.call = Some(call);
    change(&mut all);
    store(ctx, all);
}

pub fn set_even(ctx: &Context, call: (Uuid, Uuid), even: bool) {
    change(ctx, call, |all| all.even = even);
}

/// `chooseRoom`: Raum while nobody shows a picture.
pub fn choose_room(ctx: &Context, call: (Uuid, Uuid), room: bool) {
    change(ctx, call, |all| all.room = room);
}

/// Puts something on the wall; `None` takes the choice back.
pub fn enlarge(ctx: &Context, call: (Uuid, Uuid), front: Option<Front>) {
    change(ctx, call, |all| {
        all.front = front;
        if front.is_some() {
            all.even = false;
        }
    });
}

/// Hangs the whiteboard on the wall, or takes it off the stage.
pub fn show_board(ctx: &Context, call: (Uuid, Uuid), shown: bool) {
    change(ctx, call, |all| {
        all.board = shown;
        if shown {
            all.front = Some(Front::Board);
            all.even = false;
        } else if all.front == Some(Front::Board) {
            all.front = None;
        }
    });
}

/// Whether the whiteboard is on the stage of `call`.
pub fn board_shown(ctx: &Context, call: (Uuid, Uuid)) -> bool {
    of_call(load(ctx), call).board
}

/// Pointer moves, presses and keys keep the controls in sight.
pub fn wake(ctx: &Context) {
    let mut all = load(ctx);
    all.awake_until = ctx.input(|i| i.time) + CONTROLS_IDLE;
    store(ctx, all);
}

/// How long the controls over the full screen still stay, in seconds.
pub fn awake_for(ctx: &Context) -> f64 {
    load(ctx).awake_until - ctx.input(|i| i.time)
}

/// `PAN_MAX`: how far from the centre a voice plays at the stage's edge
/// (GEL-194); mild, so that it stays in both ears.
const PAN_MAX: f64 = 0.6;

/// `panFor`: where the voice of a tile's person plays, from -0.6 (left) to
/// 0.6 (right): the middle of the tile on the stage's width.
pub fn pan_for(rect: Rect, stage_width: f32) -> f64 {
    if stage_width <= 0.0 {
        return 0.0;
    }
    let middle = f64::from(rect.center().x / stage_width) * 2.0 - 1.0;
    f64::from(js_round(middle.clamp(-1.0, 1.0) * PAN_MAX * 100.0)) / 100.0
}

/// Whether a press of `key` toggles full screen: F alone, not the
/// push-to-talk key, and with Strg, Alt, ⌘ or Umschalt it stays the shell's.
pub fn fullscreen_key(
    key: egui::Key,
    modifiers: egui::Modifiers,
    repeat: bool,
    ptt: Option<egui::Key>,
) -> bool {
    !modifiers.any() && !repeat && Some(key) != ptt && key == egui::Key::F
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> StageRect {
        StageRect::new(x, y, w, h)
    }

    /// The stage at 1280x720, 960x540, 640x480 and 480x360.
    const SIZES: [Vec2; 4] = [
        vec2(696.0, 580.0),
        vec2(600.0, 400.0),
        vec2(616.0, 340.0),
        vec2(456.0, 224.0),
    ];

    fn people(count: usize, cameras: usize) -> Cast {
        Cast {
            places: (0..count).map(|i| i < cameras).collect(),
            plus: true,
            ..Cast::default()
        }
    }

    /// Everything the plan placed, apart from what scrolls out of sight.
    fn all(plan: &Plan) -> Vec<Rect> {
        let mut all: Vec<Rect> = plan.wall.into_iter().collect();
        all.extend(&plan.small);
        all.extend(&plan.places);
        all.extend(plan.plus);
        all
    }

    /// Whatever is on the stage, nothing overlaps, and nothing leaves the
    /// stage but along the way it scrolls.
    #[test]
    fn nothing_overlaps_or_leaves_the_stage() {
        for size in SIZES {
            for count in [1, 2, 5, 8, 25] {
                for (wall, small, even) in [
                    (None, 0, false),
                    (None, 1, false),
                    (Some(false), 0, false),
                    (Some(false), 1, false),
                    (Some(false), 4, false),
                    (Some(true), 2, false),
                    (Some(false), 3, true),
                ] {
                    let cast = Cast {
                        wall,
                        small,
                        even,
                        ..people(count, count / 2)
                    };
                    let plan = plan(size, &cast);
                    let rects = all(&plan);
                    assert_eq!(
                        rects.len(),
                        usize::from(wall.is_some()) + small + count + 1,
                        "{cast:?}"
                    );
                    let whole = match plan.scroll {
                        Scroll::No => size,
                        Scroll::Down(height) => vec2(size.x, height),
                        Scroll::Along(width) => vec2(width, size.y),
                    };
                    let stage = Rect::from_min_size(egui::Pos2::ZERO, whole).expand(0.5);
                    for (i, rect) in rects.iter().enumerate() {
                        assert!(
                            stage.contains_rect(*rect),
                            "{rect:?} in {stage:?}: {cast:?}"
                        );
                        for other in &rects[i + 1..] {
                            let common = rect.intersect(*other);
                            assert!(
                                common.width() <= 0.5 || common.height() <= 0.5,
                                "{rect:?} over {other:?} at {size:?}: {cast:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// vo10: a Live is always 16:9 and by far the largest thing there.
    #[test]
    fn a_live_is_wide_and_large() {
        for size in SIZES {
            for small in [0, 2] {
                let cast = Cast {
                    wall: Some(false),
                    small,
                    ..people(5, 1)
                };
                let plan = plan(size, &cast);
                let wall = plan.wall.expect("a wall");
                assert!(
                    (wall.width() / wall.height() - WIDE).abs() < 0.03,
                    "{wall:?}"
                );
                let largest = plan
                    .small
                    .iter()
                    .chain(&plan.places)
                    .map(|r| r.area())
                    .fold(0.0, f32::max);
                assert!(wall.area() > 2.0 * largest, "{wall:?} at {size:?}");
                for picture in &plan.small {
                    assert!((picture.width() / picture.height() - WIDE).abs() < 0.05);
                    assert!(picture.width() >= 128.0, "{picture:?} at {size:?}");
                }
            }
        }
    }

    /// vo45: no camera is cut to a strip, and none gets too small to press.
    #[test]
    fn cameras_are_between_four_by_three_and_wide() {
        for size in SIZES {
            for count in [1, 2, 5, 8, 25] {
                for place in plan(size, &people(count, count)).places {
                    let aspect = place.width() / place.height();
                    assert!((1.3..=1.8).contains(&aspect), "{place:?} at {size:?}");
                    assert!(place.width() >= 128.0, "{place:?} at {size:?}");
                }
            }
        }
    }

    /// Two people without a picture sit beside each other, not at the two
    /// ends of the stage, and the plus does not push them aside.
    #[test]
    fn people_without_pictures_keep_together() {
        let size = SIZES[0];
        let two = plan(size, &people(2, 0)).places;
        assert_eq!(two[0].top(), two[1].top());
        assert!(two[1].left() - two[0].right() <= GAP);
        let middle = (two[0].left() + two[1].right()) / 2.0;
        assert!((middle - size.x / 2.0).abs() <= 1.0, "{two:?}");
    }

    /// The row gets lower before anybody scrolls out of it.
    #[test]
    fn eight_people_fit_in_front_of_a_live() {
        let cast = Cast {
            wall: Some(false),
            ..people(6, 1)
        };
        assert_eq!(plan(SIZES[0], &cast).scroll, Scroll::No);
        let cast = Cast {
            wall: Some(false),
            ..people(25, 1)
        };
        assert!(matches!(plan(SIZES[0], &cast).scroll, Scroll::Along(_)));
    }

    /// The places are in the same order with a Live on the wall and without.
    #[test]
    fn the_places_keep_their_order_in_the_row() {
        let size = SIZES[0];
        let cast = Cast {
            wall: Some(false),
            ..people(8, 2)
        };
        let row = plan(size, &cast).places;
        assert!(row.windows(2).all(|two| two[0].right() < two[1].left()));
        let grid = plan(size, &people(8, 2)).places;
        assert!(
            grid.windows(2)
                .all(|two| { two[0].top() < two[1].top() || two[0].right() < two[1].left() })
        );
    }

    #[test]
    fn alone_the_own_place_leads_and_the_rest_fits() {
        for size in SIZES {
            for guests in [0, 3, 30] {
                let alone = alone(size, guests, true, true);
                let stage = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut all = vec![alone.own];
                all.extend(&alone.guests);
                all.extend(alone.link);
                for (i, rect) in all.iter().enumerate() {
                    assert!(stage.contains_rect(*rect), "{rect:?} at {size:?}");
                    assert!(
                        all[i + 1..]
                            .iter()
                            .all(|o| !rect.shrink(0.5).intersects(*o))
                    );
                }
                assert!(stage.contains_rect(alone.plus.expect("a plus")));
                assert!(alone.guests.len() <= guests);
                let own = circle(alone.own);
                for guest in &alone.guests {
                    assert!(circle(*guest).width() < own.width());
                }
            }
        }
        assert_eq!(alone(SIZES[0], 3, true, true).guests.len(), 3);
    }

    #[test]
    fn the_wall_takes_what_was_chosen_else_someones_live() {
        let me = Uuid::from_u128(1);
        let (jonas, mira) = (Uuid::from_u128(2), Uuid::from_u128(3));
        let live = |user| PicId {
            user,
            kind: Kind::Live,
        };
        let camera = PicId {
            user: jonas,
            kind: Kind::Camera,
        };
        let lives = [(live(me), true), (live(jonas), false), (live(mira), true)];
        let of = |chosen, board| front(chosen, board, &lives, &[camera], Some(me));
        // Mira's plays here already.
        assert_eq!(of(None, false), Some(Front::Picture(live(mira))));
        let chosen = Some(Front::Picture(camera));
        assert_eq!(of(chosen, false), chosen);
        assert_eq!(of(Some(Front::Board), true), Some(Front::Board));
        // What was chosen is gone.
        assert_eq!(
            of(Some(Front::Board), false),
            Some(Front::Picture(live(mira)))
        );
        // Neither the own Live nor a camera goes there by itself.
        assert_eq!(front(None, true, &lives[..1], &[camera], Some(me)), None);
    }

    /// F alone, as the call's other keys.
    #[test]
    fn f_alone_is_the_full_screens_key() {
        use egui::{Key, Modifiers};
        assert!(fullscreen_key(Key::F, Modifiers::NONE, false, None));
        assert!(!fullscreen_key(Key::F, Modifiers::COMMAND, false, None));
        assert!(!fullscreen_key(Key::F, Modifiers::NONE, true, None));
        assert!(!fullscreen_key(
            Key::F,
            Modifiers::NONE,
            false,
            Some(Key::F)
        ));
        assert!(!fullscreen_key(Key::K, Modifiers::NONE, false, None));
    }

    #[test]
    fn choices_end_with_the_call() {
        let ctx = Context::default();
        let call = (Uuid::from_u128(1), Uuid::from_u128(2));
        let now = |joined| choices(&ctx, call, joined);
        sync(&ctx, Some(call));
        set_even(&ctx, call, true);
        choose_room(&ctx, call, true);
        assert!(now(Some(call)).even);
        // Large, a picture is not one of many alike; Raum outlasts it.
        let front = Front::Picture(PicId {
            user: Uuid::from_u128(3),
            kind: Kind::Camera,
        });
        enlarge(&ctx, call, Some(front));
        let large = now(Some(call));
        assert_eq!(
            (large.front, large.even, large.room),
            (Some(front), false, true)
        );
        let other = (Uuid::from_u128(1), Uuid::from_u128(4));
        assert_eq!(choices(&ctx, other, Some(call)).front, None);
        assert_eq!(now(None).front, None);
        assert!(!now(None).room);
    }

    #[test]
    fn a_first_camera_leaves_everybody_in_their_place() {
        let rows = |places: &[bool]| {
            let cast = Cast {
                places: places.to_vec(),
                plus: true,
                ..Cast::default()
            };
            let places = plan(vec2(712.0, 580.0), &cast).places;
            let row = |at: &Rect| places.iter().filter(|p| p.center().y < at.top()).count();
            let rows = places.iter().map(row).collect::<Vec<_>>();
            (rows, places.iter().map(Rect::center).collect::<Vec<_>>())
        };
        let sound = rows(&[false; 5]);
        assert_eq!(sound.0, [0, 0, 0, 3, 3]);
        assert_eq!(rows(&[false, false, false, true, false]), sound);
        // With most of them in the picture the pictures get the larger rows.
        assert_eq!(rows(&[true; 5]).0, [0, 0, 2, 2, 4]);
    }

    #[test]
    fn going_live_moves_nobody_where_the_corner_is_free() {
        let size = vec2(712.0, 580.0);
        let live = Cast {
            small: 1,
            ..people(5, 0)
        };
        assert_eq!(plan(size, &live).places, plan(size, &people(5, 0)).places);
    }

    /// Circles get small before anybody scrolls out of sight.
    #[test]
    fn everybody_is_in_sight_without_pictures() {
        for (size, count) in [(vec2(712.0, 580.0), 25), (vec2(392.0, 228.0), 5)] {
            assert_eq!(plan(size, &people(count, 0)).scroll, Scroll::No, "{count}");
        }
    }

    /// Who is out of sight in the row shows by a place that is cut.
    #[test]
    fn a_row_that_scrolls_ends_in_a_cut_place() {
        for size in SIZES.into_iter().chain([vec2(392.0, 228.0)]) {
            for (count, cameras, small) in [(25, 0, 0), (25, 1, 0), (25, 25, 0), (5, 2, 2)] {
                let cast = Cast {
                    wall: Some(false),
                    small,
                    ..people(count, cameras)
                };
                let plan = plan(size, &cast);
                if !matches!(plan.scroll, Scroll::Along(_)) {
                    assert_eq!(count, 5, "{size:?}");
                    continue;
                }
                let pictures = plan.small[small - plan.small_in_row..].iter();
                let pictures = pictures.map(|at| (at, true));
                let places = plan.places.iter().enumerate();
                let places = places.map(|(i, at)| (at, i < cameras));
                let cut = pictures.chain(places).any(|(at, picture)| {
                    let seen = (size.x - at.left()) / at.width();
                    let least = if picture { 0.25 } else { 0.5 };
                    (least..=0.75).contains(&seen)
                });
                assert!(cut, "{count}, {cameras} cameras, {small} Lives at {size:?}");
            }
        }
    }

    #[test]
    fn the_whiteboard_leaves_the_wall_with_its_place() {
        let ctx = Context::default();
        let call = (Uuid::from_u128(1), Uuid::from_u128(2));
        sync(&ctx, Some(call));
        show_board(&ctx, call, true);
        assert!(board_shown(&ctx, call));
        assert_eq!(choices(&ctx, call, Some(call)).front, Some(Front::Board));
        show_board(&ctx, call, false);
        assert!(!board_shown(&ctx, call));
        assert_eq!(choices(&ctx, call, Some(call)).front, None);
    }

    #[test]
    fn the_room_seats_everyone_or_nobody() {
        let people = |seats: &[u8]| seats.iter().copied().map(Some).collect::<Vec<_>>();
        let all = |count: u8| people(&(0..count).collect::<Vec<_>>());
        let mut seats = vec![None; 12];
        (seats[0], seats[2]) = (Some(1), Some(0));
        assert_eq!(room_seats(&people(&[2, 0])), Some(seats));
        assert_eq!(room_seats(&all(12)).map(|s| s.len()), Some(12));
        // The thirteenth person brings the second row, and who sits there
        // keeps it while others leave.
        assert_eq!(room_seats(&all(13)).map(|s| s.len()), Some(24));
        assert_eq!(room_seats(&people(&[17])).map(|s| s[17]), Some(Some(0)));
        // Nobody, someone without a seat (all taken), two on one, and a seat
        // there is not.
        assert_eq!(room_seats(&[]), None);
        assert_eq!(room_seats(&[Some(0), None]), None);
        assert_eq!(room_seats(&people(&[3, 3])), None);
        assert_eq!(room_seats(&people(&[24])), None);
    }

    /// The numbers of web/src/voice/stage.test.ts.
    #[test]
    fn the_room_matches_the_web() {
        let room = room_rects(12, 696, 648).unwrap();
        assert_eq!(room.table, r(125, 274, 446, 100));
        assert_eq!(room.seats.len(), 12);
        assert_eq!(room.seats[0], r(302, 94, 92, 148));
        assert_eq!(room.seats[2], r(502, 118, 92, 148));
        assert_eq!(room.seats[3], r(602, 250, 92, 148));
        assert_eq!(room.seats[6], r(302, 406, 92, 148));
        assert_eq!(room.seats[9], r(2, 250, 92, 148));
        for (width, height) in [(696, 648), (1600, 500), (640, 900)] {
            let seats = room_rects(ROOM_SEATS, width, height).unwrap().seats;
            assert_eq!(seats.len(), ROOM_SEATS);
            for (i, a) in seats.iter().enumerate() {
                assert!(a.x >= 0 && a.y >= 0 && a.x + a.w <= width && a.y + a.h <= height);
                assert!(seats[i + 1..].iter().all(|b| a.x + a.w <= b.x
                    || b.x + b.w <= a.x
                    || a.y + a.h <= b.y
                    || b.y + b.h <= a.y));
            }
        }
        assert_eq!(room_rects(12, 342, 600), None);
        assert_eq!(room_rects(12, 900, 260), None);
        assert_eq!(room_rects(24, 900, 400), None);
    }

    /// GEL-194: the numbers of web/src/voice/stage.test.ts.
    #[test]
    fn places_match_the_web() {
        let at =
            |x: f32, w: f32| pan_for(Rect::from_min_size(pos2(x, 0.0), vec2(w, 100.0)), 1000.0);
        assert_eq!(at(450.0, 100.0), 0.0);
        assert_eq!((at(0.0, 100.0), at(900.0, 100.0)), (-0.54, 0.54));
        assert_eq!((at(200.0, 100.0), at(700.0, 100.0)), (-0.3, 0.3));
        assert_eq!((at(0.0, 0.0), at(1000.0, 0.0)), (-0.6, 0.6));
        assert_eq!((at(-5000.0, 100.0), at(5000.0, 100.0)), (-0.6, 0.6));
        assert_eq!(
            pan_for(Rect::from_min_size(pos2(10.0, 0.0), vec2(10.0, 10.0)), 0.0),
            0.0
        );
    }
}
