//! How a room's pictures are laid out (web voice/stage.ts) and the stage's
//! choices for the call (voice/stageView.ts): Raster gives every picture a
//! tile sized to fill the stage, Fokus one picture over a row of the
//! others and the people, Kino one picture over the window with small
//! pictures in its corner. Without pictures the people may sit on seats
//! around a table (Raum, GEL-205).

use egui::{Context, Id};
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

/// A tile's place on the stage, in px from its top left corner.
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

/// `GridFit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridFit {
    pub columns: i32,
    pub rows: i32,
    pub width: i32,
    pub height: i32,
}

/// `TILE_ASPECT`: never narrower than square nor wider than 16:9.
pub const TILE_ASPECT: (f64, f64) = (1.0, 16.0 / 9.0);
pub const WIDE: (f64, f64) = (16.0 / 9.0, 16.0 / 9.0);
pub const STAGE_GAP: f64 = 12.0;
pub const STRIP_HEIGHT: i32 = 96;
pub const STRIP_TILE: i32 = 171;
pub const STRIP_GAP: i32 = 10;
/// `KINO_THUMB`.
const KINO_PICTURE: f64 = 160.0;
const KINO_PERSON: f64 = 90.0;
const KINO_HEIGHT: f64 = 90.0;
/// From the stage's bottom to clear of Kino's small pictures.
pub const KINO_ABOVE_STRIP: f32 = (KINO_BOTTOM + KINO_HEIGHT) as f32 + 8.0;
const KINO_GAP: f64 = 8.0;
const KINO_RIGHT: f64 = 16.0;
const KINO_BOTTOM: f64 = 24.0;
/// Overlaid controls hide after this long without a pointer or key.
pub const CONTROLS_IDLE: f64 = 3.0;
/// No picture yet: a spinner after this, then the news that none arrives.
pub const FRAME_LOADING: f64 = 0.3;
pub const FRAME_STALLED: f64 = 8.0;

/// JavaScript's `Math.round` (halves towards +∞).
fn js_round(v: f64) -> i32 {
    (v + 0.5).floor() as i32
}

/// `rasterOrder`: a pinned picture first, then the Lives, then the cameras.
pub fn raster_order<T: Clone>(
    shares: &[T],
    cameras: &[T],
    pinned: Option<PicId>,
    id: impl Fn(&T) -> PicId,
) -> Vec<T> {
    let all: Vec<T> = shares.iter().chain(cameras).cloned().collect();
    match all.iter().position(|t| Some(id(t)) == pinned) {
        Some(at) => {
            let mut out = vec![all[at].clone()];
            out.extend(
                all.iter()
                    .enumerate()
                    .filter(|(i, _)| *i != at)
                    .map(|(_, t)| t.clone()),
            );
            out
        }
        None => all,
    }
}

/// `focusOf`: the pinned picture, else someone else's Live, the own Live,
/// someone else's camera, the own camera.
pub fn focus_of<T: Clone>(
    shares: &[T],
    cameras: &[T],
    pinned: Option<PicId>,
    me: Option<Uuid>,
    id: impl Fn(&T) -> PicId,
) -> Option<T> {
    let user = |t: &T| id(t).user;
    shares
        .iter()
        .chain(cameras)
        .find(|t| Some(id(t)) == pinned)
        .or_else(|| shares.iter().find(|t| Some(user(t)) != me))
        .or(shares.first())
        .or_else(|| cameras.iter().find(|t| Some(user(t)) != me))
        .or(cameras.first())
        .cloned()
}

/// `fitGrid`: of every number of columns, the one whose tiles come out
/// largest; ties keep the fewer columns.
pub fn fit_grid(
    count: usize,
    width: f64,
    height: f64,
    gap: f64,
    aspect: (f64, f64),
) -> Option<GridFit> {
    if count < 1 || width <= 0.0 || height <= 0.0 || width.is_nan() || height.is_nan() {
        return None;
    }
    let mut best = None;
    let mut best_area = 0.0;
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let cell_w = (width - gap * (columns as f64 - 1.0)) / columns as f64;
        let cell_h = (height - gap * (rows as f64 - 1.0)) / rows as f64;
        if cell_w <= 0.0 || cell_h <= 0.0 {
            continue;
        }
        let tile_w = cell_w.min(cell_h * aspect.1);
        let tile_h = cell_h.min(tile_w / aspect.0);
        let area = tile_w * tile_h;
        if area > best_area + 0.5 {
            best_area = area;
            best = Some(GridFit {
                columns: columns as i32,
                rows: rows as i32,
                width: tile_w.floor() as i32,
                height: tile_h.floor() as i32,
            });
        }
    }
    best
}

/// `rasterRects`: fitGrid's tiles centred on the stage, a short last row
/// centred under the others.
pub fn raster_rects(count: usize, width: i32, height: i32) -> Vec<StageRect> {
    let gap = STAGE_GAP as i32;
    let Some(fit) = fit_grid(count, width as f64, height as f64, STAGE_GAP, TILE_ASPECT) else {
        return Vec::new();
    };
    let span = |n: i32, size: i32| n * size + (n - 1) * gap;
    let top = js_round(f64::from(height - span(fit.rows, fit.height)) / 2.0);
    (0..count as i32)
        .map(|index| {
            let row = index / fit.columns;
            let column = index - row * fit.columns;
            let in_row = fit.columns.min(count as i32 - row * fit.columns);
            let left = js_round(f64::from(width - span(in_row, fit.width)) / 2.0);
            StageRect::new(
                left + column * (fit.width + gap),
                top + row * (fit.height + gap),
                fit.width,
                fit.height,
            )
        })
        .collect()
}

/// `focusRects`: the largest 16:9 picture above a row of `strip_count`
/// small tiles, both centred.
pub fn focus_rects(
    strip_count: usize,
    width: i32,
    height: i32,
) -> Option<(StageRect, Vec<StageRect>)> {
    let gap = STAGE_GAP as i32;
    let strip = if strip_count > 0 {
        STRIP_HEIGHT + gap
    } else {
        0
    };
    let fit = fit_grid(1, width as f64, f64::from(height - strip), 0.0, WIDE)?;
    let n = strip_count as i32;
    let tile = if n == 0 {
        // JavaScript: floor(x / 0) is Infinity, min(171, ∞) = 171.
        STRIP_TILE
    } else {
        STRIP_TILE.min((f64::from(width - STRIP_GAP * (n - 1)) / f64::from(n)).floor() as i32)
    }
    .max(0);
    let row = n * tile + (n - 1) * STRIP_GAP;
    let left = js_round(f64::from(width - row) / 2.0);
    let focus = StageRect::new(
        js_round(f64::from(width - fit.width) / 2.0),
        js_round(f64::from(height - strip - fit.height) / 2.0),
        fit.width,
        fit.height,
    );
    let tiles = (0..n)
        .map(|i| {
            StageRect::new(
                left + i * (tile + STRIP_GAP),
                height - STRIP_HEIGHT,
                tile,
                STRIP_HEIGHT,
            )
        })
        .collect();
    Some((focus, tiles))
}

/// A small picture in Kino: a camera or Live, or a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thumb {
    Picture,
    Person,
}

/// `kinoRects`: the largest 16:9 picture, the others as small pictures
/// over its bottom right corner, smaller when they would not fit.
pub fn kino_rects(
    thumbs: &[Thumb],
    width: i32,
    height: i32,
) -> Option<(StageRect, Vec<StageRect>)> {
    let fit = fit_grid(1, width as f64, height as f64, 0.0, WIDE)?;
    let widths: Vec<f64> = thumbs
        .iter()
        .map(|t| match t {
            Thumb::Picture => KINO_PICTURE,
            Thumb::Person => KINO_PERSON,
        })
        .collect();
    let row = widths.iter().sum::<f64>() + KINO_GAP * (widths.len() as f64 - 1.0);
    let scale = if row > 0.0 {
        1.0_f64.min((f64::from(width) - 2.0 * KINO_RIGHT) / row)
    } else {
        1.0
    };
    let mut x = f64::from(width) - KINO_RIGHT - row * scale;
    let thumb_h = (KINO_HEIGHT * scale).floor() as i32;
    let focus = StageRect::new(
        js_round(f64::from(width - fit.width) / 2.0),
        js_round(f64::from(height - fit.height) / 2.0),
        fit.width,
        fit.height,
    );
    let strip = widths
        .iter()
        .map(|size| {
            let rect = StageRect::new(
                js_round(x),
                height - KINO_BOTTOM as i32 - thumb_h,
                (size * scale).floor() as i32,
                thumb_h,
            );
            x += (size + KINO_GAP) * scale;
            rect
        })
        .collect();
    Some((focus, strip))
}

/// `StageView`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Raster,
    Fokus,
}

/// `stageViewFor`: Fokus while someone else is live, unless picked.
pub fn view_for(picked: Option<View>, others_live: bool) -> View {
    picked.unwrap_or(if others_live {
        View::Fokus
    } else {
        View::Raster
    })
}

/// What the header offers (`StageView`): the views of the pictures, or
/// without pictures Raster and Raum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageView {
    Pictures(View),
    Raum,
}

/// `ROOM_ROW`: twelve seats around the table, and behind them a second row
/// of twelve. The server gives everyone their seat.
pub const ROOM_ROW: usize = 12;
pub const ROOM_SEATS: usize = 2 * ROOM_ROW;

/// `roomSeats`: which of `people`, given by their seats, sits where; `None`
/// for a free one. The second row is there when the first is too small for
/// everyone, or someone sits in it. `None` altogether where the room cannot
/// show everyone: more people than seats, or someone without one, as
/// everyone is on a v0.24 server (remove in v0.26).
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

/// What a key does to Kino (`kinoKey`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KinoKey {
    Toggle,
    Leave,
}

/// `kinoKey`: K turns Kino on and off, Esc leaves it; keys with Strg,
/// Alt, ⌘ or Umschalt stay the shell's, and so does the push-to-talk key.
pub fn kino_key(
    key: egui::Key,
    modifiers: egui::Modifiers,
    repeat: bool,
    kino: bool,
    ptt: Option<egui::Key>,
) -> Option<KinoKey> {
    if modifiers.ctrl || modifiers.command || modifiers.mac_cmd || modifiers.alt || modifiers.shift
    {
        return None;
    }
    if key == egui::Key::Escape {
        return kino.then_some(KinoKey::Leave);
    }
    if repeat || Some(key) == ptt {
        return None;
    }
    (key == egui::Key::K).then_some(KinoKey::Toggle)
}

/// The stage's choices for one call (`useStageChoices`): they last for
/// the call, also when its page is left and opened again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Choices {
    /// `serverId/channelId` of the call the choices belong to.
    pub call: Option<(Uuid, Uuid)>,
    pub view: Option<View>,
    /// Raum was picked for the time without pictures (GEL-205). It outlasts
    /// the pictures in between.
    pub room: bool,
    pub pinned: Option<PicId>,
    /// The call seen last frame: a call that ends takes its choices along.
    joined: Option<(Uuid, Uuid)>,
    pub kino: bool,
    /// Kino's controls stay awake until this time.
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

/// This call's choices (`choicesFor`), after dropping those of a call that
/// ended or moved since the last frame.
pub fn choices(ctx: &Context, call: (Uuid, Uuid), joined: Option<(Uuid, Uuid)>) -> Choices {
    let mut all = sync(ctx, joined);
    if all.call != Some(call) {
        // Kino is the page's, not the call's: it stays.
        all = Choices {
            joined: all.joined,
            kino: all.kino,
            awake_until: all.awake_until,
            ..Choices::default()
        };
    }
    all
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
    let mut all = load(ctx);
    if all.call != Some(call) {
        all = Choices {
            joined: all.joined,
            kino: all.kino,
            awake_until: all.awake_until,
            ..Choices::default()
        };
    }
    all.call = Some(call);
    change(&mut all);
    store(ctx, all);
}

/// `chooseView`.
pub fn choose_view(ctx: &Context, call: (Uuid, Uuid), view: View) {
    change(ctx, call, |all| all.view = Some(view));
}

/// `chooseRoom`: Raum or Raster while nobody shows a picture.
pub fn choose_room(ctx: &Context, call: (Uuid, Uuid), room: bool) {
    change(ctx, call, |all| all.room = room);
}

/// `pinPicture`: pins a picture to the front, which is Fokus; `None` unpins
/// and keeps the view.
pub fn pin(ctx: &Context, call: (Uuid, Uuid), id: Option<PicId>) {
    change(ctx, call, |all| {
        all.pinned = id;
        if id.is_some() {
            all.view = Some(View::Fokus);
        }
    });
}

/// Kino on or off for the call's page; on wakes the controls.
pub fn set_kino(ctx: &Context, on: bool) {
    let mut all = load(ctx);
    all.kino = on;
    if on {
        all.awake_until = ctx.input(|i| i.time) + CONTROLS_IDLE;
    }
    store(ctx, all);
}

/// Pointer moves, presses and keys keep Kino's controls in sight.
pub fn wake(ctx: &Context) {
    let mut all = load(ctx);
    all.awake_until = ctx.input(|i| i.time) + CONTROLS_IDLE;
    store(ctx, all);
}

/// Whether Kino runs (the shell hides its parts for it).
pub fn kino(ctx: &Context) -> bool {
    load(ctx).kino
}

/// `PAN_MAX`: how far from the centre a voice plays at the stage's edge
/// (GEL-194); mild, so that it stays in both ears.
const PAN_MAX: f64 = 0.6;

/// `panFor`: where the voice of a tile's person plays, from -0.6 (left) to
/// 0.6 (right): the middle of the tile on the stage's width.
pub fn pan_for(rect: StageRect, stage_width: i32) -> f64 {
    if stage_width <= 0 {
        return 0.0;
    }
    let middle = (f64::from(rect.x) + f64::from(rect.w) / 2.0) / f64::from(stage_width) * 2.0 - 1.0;
    f64::from(js_round(middle.clamp(-1.0, 1.0) * PAN_MAX * 100.0)) / 100.0
}

/// `PERSON_TILE`: a call without pictures puts its people on the stage,
/// each in a tile of [`raster_rects`]' size: the avatar a third of the
/// tile's height, between 36 and 96 pixels; below 180 pixels high a
/// smaller name and no status line.
pub const PERSON_AVATAR_MIN: f32 = 36.0;
pub const PERSON_AVATAR_MAX: f32 = 96.0;
pub const PERSON_AVATAR_SHARE: f32 = 0.34;
pub const PERSON_SMALL_BELOW: f32 = 180.0;

/// `personTile`: the avatar's diameter on a people stage tile this high,
/// and whether the tile is the small one.
pub fn person_tile(height: f32) -> (f32, bool) {
    let avatar = js_round(f64::from(height * PERSON_AVATAR_SHARE)) as f32;
    (
        avatar.clamp(PERSON_AVATAR_MIN, PERSON_AVATAR_MAX),
        height < PERSON_SMALL_BELOW,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> StageRect {
        StageRect::new(x, y, w, h)
    }

    #[test]
    fn raster_matches_the_web() {
        // 1280×800, stage 944×612 / 944×556 (ui-voice.md §3.3).
        assert_eq!(raster_rects(1, 944, 612), vec![r(0, 0, 944, 612)]);
        assert_eq!(raster_rects(1, 944, 556), vec![r(0, 0, 944, 556)]);
        let two = raster_rects(2, 944, 612);
        assert_eq!((two[0].w, two[0].h, two[0].y), (466, 466, 73));
        assert_eq!(raster_rects(2, 944, 556)[0].y, 45);
        let three = raster_rects(3, 944, 612);
        assert_eq!((three[0].w, three[0].h), (466, 300));
        assert_eq!((three[2].x, three[2].y), (239, 312));
        let five = raster_rects(5, 944, 612);
        assert_eq!((five[0].w, five[0].h), (306, 300));
        assert_eq!(
            five.iter().map(|r| r.x).collect::<Vec<_>>(),
            vec![1, 319, 637, 160, 478]
        );
        // 1600×900.
        assert_eq!(raster_rects(1, 1264, 656), vec![r(49, 0, 1166, 656)]);
        let three = raster_rects(3, 1264, 712);
        assert_eq!(
            three,
            vec![
                r(4, 0, 622, 350),
                r(638, 0, 622, 350),
                r(321, 362, 622, 350)
            ]
        );
        assert!(raster_rects(2, 0, 100).is_empty());
    }

    #[test]
    fn focus_matches_the_web() {
        let (focus, strip) = focus_rects(0, 944, 612).unwrap();
        assert_eq!(focus, r(0, 41, 944, 531));
        assert!(strip.is_empty());
        let (focus, strip) = focus_rects(1, 944, 612).unwrap();
        assert_eq!(focus, r(24, 0, 896, 504));
        assert_eq!(strip, vec![r(387, 516, 171, 96)]);
        let (_, strip) = focus_rects(3, 944, 612).unwrap();
        assert_eq!(
            strip.iter().map(|r| r.x).collect::<Vec<_>>(),
            vec![206, 387, 568]
        );
        let (_, strip) = focus_rects(6, 944, 612).unwrap();
        assert_eq!((strip[0].x, strip[0].w), (0, 149));
        let (_, strip) = focus_rects(8, 944, 612).unwrap();
        assert_eq!((strip[0].x, strip[0].w), (1, 109));
        let (focus, strip) = focus_rects(1, 1264, 712).unwrap();
        assert_eq!(focus, r(96, 0, 1073, 604));
        assert_eq!(strip[0], r(547, 616, 171, 96));
    }

    #[test]
    fn kino_matches_the_web() {
        let (focus, strip) = kino_rects(&[Thumb::Picture], 1280, 744).unwrap();
        assert_eq!(focus, r(0, 12, 1280, 720));
        assert_eq!(strip, vec![r(1104, 630, 160, 90)]);
        let (_, strip) = kino_rects(&[Thumb::Picture, Thumb::Person], 1280, 744).unwrap();
        assert_eq!(strip, vec![r(1006, 630, 160, 90), r(1174, 630, 90, 90)]);
        let (focus, strip) = kino_rects(&[Thumb::Picture], 1600, 844).unwrap();
        assert_eq!(focus, r(50, 0, 1500, 844));
        assert_eq!(strip[0], r(1424, 730, 160, 90));
    }

    #[test]
    fn orders_and_focus() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let id = |p: &PicId| *p;
        let shares = [PicId {
            user: a,
            kind: Kind::Live,
        }];
        let cameras = [
            PicId {
                user: a,
                kind: Kind::Camera,
            },
            PicId {
                user: b,
                kind: Kind::Camera,
            },
        ];
        let pinned = Some(cameras[1]);
        assert_eq!(
            raster_order(&shares, &cameras, pinned, id),
            vec![cameras[1], shares[0], cameras[0]]
        );
        // Someone else's Live wins over the own; the own wins over cameras.
        assert_eq!(
            focus_of(&shares, &cameras, None, Some(b), id),
            Some(shares[0])
        );
        assert_eq!(
            focus_of(&shares, &cameras, None, Some(a), id),
            Some(shares[0])
        );
        assert_eq!(focus_of(&[], &cameras, None, Some(a), id), Some(cameras[1]));
        assert_eq!(focus_of(&shares, &cameras, pinned, Some(a), id), pinned);
        assert_eq!(view_for(None, true), View::Fokus);
        assert_eq!(view_for(Some(View::Raster), true), View::Raster);
    }

    #[test]
    fn kino_keys() {
        use egui::{Key, Modifiers};
        let none = Modifiers::NONE;
        assert_eq!(
            kino_key(Key::K, none, false, false, None),
            Some(KinoKey::Toggle)
        );
        assert_eq!(
            kino_key(Key::Escape, none, false, true, None),
            Some(KinoKey::Leave)
        );
        assert_eq!(kino_key(Key::Escape, none, false, false, None), None);
        assert_eq!(kino_key(Key::K, Modifiers::CTRL, false, false, None), None);
        assert_eq!(kino_key(Key::K, none, true, false, None), None);
        assert_eq!(kino_key(Key::K, none, false, false, Some(Key::K)), None);
    }

    #[test]
    fn choices_end_with_the_call() {
        let ctx = Context::default();
        let call = (Uuid::from_u128(1), Uuid::from_u128(2));
        sync(&ctx, Some(call));
        choose_view(&ctx, call, View::Fokus);
        assert_eq!(choices(&ctx, call, Some(call)).view, Some(View::Fokus));
        let pic = PicId {
            user: Uuid::from_u128(3),
            kind: Kind::Camera,
        };
        pin(&ctx, call, Some(pic));
        pin(&ctx, call, None);
        assert_eq!(choices(&ctx, call, Some(call)).view, Some(View::Fokus));
        assert_eq!(choices(&ctx, call, None).view, None);
        // Raum outlasts the pictures in between, and ends with the call.
        choose_room(&ctx, call, true);
        pin(&ctx, call, Some(pic));
        assert!(choices(&ctx, call, Some(call)).room);
        assert!(!choices(&ctx, call, None).room);
        // Kino belongs to the page and holds before any view is picked.
        sync(&ctx, Some(call));
        set_kino(&ctx, true);
        assert!(choices(&ctx, call, Some(call)).kino);
        assert!(kino(&ctx));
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
        // Nobody, someone without a seat (a v0.24 server, or all taken), two
        // on one, and a seat there is not.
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
        let at = |x, w| pan_for(r(x, 0, w, 100), 1000);
        assert_eq!(at(450, 100), 0.0);
        assert_eq!((at(0, 100), at(900, 100)), (-0.54, 0.54));
        assert_eq!((at(200, 100), at(700, 100)), (-0.3, 0.3));
        assert_eq!((at(0, 0), at(1000, 0)), (-0.6, 0.6));
        assert_eq!((at(-5000, 100), at(5000, 100)), (-0.6, 0.6));
        assert_eq!(pan_for(r(10, 0, 10, 10), 0), 0.0);
        let grid: Vec<f64> = raster_rects(5, 1200, 600)
            .into_iter()
            .map(|rect| pan_for(rect, 1200))
            .collect();
        assert_eq!(grid, [-0.4, 0.0, 0.4, -0.2, 0.2]);
    }

    /// The people stage of the references: 696×648 at 1280×800 with the
    /// member list open.
    #[test]
    fn people_stage_matches_the_web() {
        let two = raster_rects(2, 696, 648);
        assert_eq!(two, vec![r(66, 0, 565, 318), r(66, 330, 565, 318)]);
        assert_eq!(person_tile(318.0), (96.0, false));
        let four = raster_rects(4, 696, 648);
        assert!(four.iter().all(|t| (t.w, t.h) == (342, 318)));
        assert_eq!(four[3], r(354, 330, 342, 318));
        let many = raster_rects(25, 696, 648);
        assert!(many.iter().all(|t| (t.w, t.h) == (129, 120)));
        let mut rows: Vec<i32> = many.iter().map(|t| t.y).collect();
        rows.dedup();
        assert_eq!(rows.len(), 5);
        assert_eq!(person_tile(120.0), (41.0, true));
        assert_eq!(person_tile(60.0).0, 36.0);
        assert_eq!(person_tile(179.0), (61.0, true));
        assert_eq!(person_tile(180.0), (61.0, false));
        assert_eq!(person_tile(400.0).0, 96.0);
    }
}
