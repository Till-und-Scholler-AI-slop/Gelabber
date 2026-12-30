//! Draws the stage: everyone at their place, the pictures at the wall and
//! beside it, and the way each of them takes when something changes. Every
//! place, circle and picture is known by its person and glides
//! ([`crate::widgets::motion`]); only where they go comes from
//! [`stage::plan`].

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use egui::scroll_area::ScrollArea;
use egui::{Id, Pos2, Rect, Sense, Ui, UiBuilder, Vec2, vec2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::place::{self, At, Guest, Light};
use super::ring::{self, Candidates};
use super::session::{self, Person, Picture, Room};
use super::stage::{self, Cast, Front, Kind, PicId, Plan, Scroll};
use super::tile::{self, Place, Shown};
use super::video::Fit;
use super::{call_bar, camera_preview, chips, fullscreen, live_preview, room_view, watchers};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::settings::prefs;
use crate::screens::whiteboard;
use crate::text::{self, Block};
use crate::theme::{Theme, motion, space};
use crate::widgets::motion::{moved_rect, presence, toggled_in};
use crate::widgets::{self, Button};

/// Two presses this close together are a double click, wherever the first
/// one sent the picture.
const DOUBLE: f64 = 0.35;

/// What the stage drew last, for whoever and whatever is about to leave.
#[derive(Clone, Default)]
struct Before {
    channel: Uuid,
    frame: u64,
    /// Who was there as the stage opened: they stand at their place at once.
    opened_with: HashSet<Uuid>,
    people: HashMap<Uuid, (Person, At)>,
    pictures: HashMap<PicId, Last>,
    board: Option<Rect>,
}

#[derive(Clone)]
struct Last {
    frame: Arc<gelabber_call::Frame>,
    mirror: bool,
    at: Rect,
    radius: f32,
}

fn before_id() -> Id {
    Id::unique("gelabber-stage-before")
}

/// The first press on a picture, until it is clear that no second follows.
#[derive(Clone, Copy)]
struct Press {
    on: PicId,
    at: f64,
    pos: Pos2,
    /// It takes the picture off the wall once it stays alone.
    shrinks: bool,
}

fn press_id() -> Id {
    Id::unique("gelabber-stage-press")
}

/// What F shows in full screen: the picture under the pointer, else the one
/// on the wall.
fn aim_id() -> Id {
    Id::unique("gelabber-stage-aim")
}

pub(super) fn aim(ctx: &egui::Context) -> Option<PicId> {
    ctx.data(|d| d.get_temp::<Option<PicId>>(aim_id()))
        .flatten()
}

/// The size of the stage as it was drawn last, by which the header knows
/// whether the table fits.
fn size_id() -> Id {
    Id::unique("gelabber-stage-size")
}

/// Whether the people may sit around the table: nobody shows a picture, the
/// server gave everyone a seat, and the stage is large enough.
pub(super) fn seats(ctx: &egui::Context, room: &Room) -> Option<Vec<Option<usize>>> {
    if !room.here || room.staged() || room.conversation() {
        return None;
    }
    if stage::board_shown(ctx, (room.server, room.channel)) {
        return None;
    }
    let seats: Vec<Option<u8>> = room.occupants.iter().map(|p| p.seat).collect();
    let seats = stage::room_seats(&seats)?;
    let size: Vec2 = ctx.data(|d| d.get_temp(size_id()))?;
    stage::room_rects(seats.len(), size.x as i32, size.y as i32)?;
    Some(seats)
}

/// Everything the stage shows in this frame, and where it goes.
struct Scene<'a> {
    room: &'a Room,
    people: Vec<&'a Person>,
    lives: &'a [Picture],
    front: Option<Front>,
    /// The Lives that are not on the wall, then the whiteboard.
    small: Vec<Front>,
    board: bool,
    even: bool,
    /// The own place before joining, before this many of the people: where it
    /// is in the call.
    own_place: Option<(usize, &'a Guest)>,
    candidates: Option<Candidates>,
    guests: Vec<Guest>,
    seats: Option<Vec<Option<usize>>>,
    left_out: usize,
}

impl<'a> Scene<'a> {
    fn of(ui: &Ui, app: &mut AppCtx, room: &'a Room, stage_size: Vec2) -> Self {
        let ctx = ui.ctx();
        let call = (room.server, room.channel);
        let choices = stage::choices(ctx, call, app.call.with_state(session::joined));
        let (people, left_out) = room.people(prefs::get(ctx).only_with_picture);
        let lives = if room.here {
            &room.shares
        } else {
            &room.outside
        };
        let board = choices.board && room.here && !room.conversation();
        let playing: Vec<(PicId, bool)> = lives.iter().map(|p| (p.id, p.watching)).collect();
        let cameras: Vec<PicId> = room.cameras.iter().map(|p| p.id).collect();
        let front = stage::front(choices.front, board, &playing, &cameras, room.me);
        let mut small: Vec<Front> = lives.iter().map(|p| Front::Picture(p.id)).collect();
        small.extend(board.then_some(Front::Board));
        small.retain(|item| Some(*item) != front);
        let own_place = room.own_guest.as_ref().filter(|_| room.allowed);
        // The room lists its people by id ([`session::build`]).
        let own_place = own_place.map(|own| {
            let before = people.iter().filter(|p| p.id < own.id).count();
            (before, own)
        });
        let alone = people.len() + usize::from(own_place.is_some()) == 1;
        let (candidates, guests) =
            if alone && room.can_ring() && front.is_none() && small.is_empty() {
                let (from, people) = Candidates::of(ctx, app, room.server, room.channel);
                (Some(from), people)
            } else {
                (None, Vec::new())
            };
        ctx.data_mut(|d| d.insert_temp(size_id(), stage_size));
        Self {
            seats: choices.room.then(|| seats(ctx, room)).flatten(),
            room,
            people,
            lives,
            front,
            small,
            board,
            even: choices.even,
            own_place,
            candidates,
            guests,
            left_out,
        }
    }

    /// The camera at someone's own place: not the one on the wall.
    fn camera(&self, user: Uuid) -> Option<&'a Picture> {
        let camera = self.room.cameras.iter().find(|p| p.id.user == user)?;
        (self.front != Some(Front::Picture(camera.id))).then_some(camera)
    }

    /// Nobody else and nothing to look at: the own place is large.
    fn alone(&self) -> bool {
        self.people.len() + usize::from(self.own_place.is_some()) == 1
            && self.front.is_none()
            && self.small.is_empty()
    }

    fn cast(&self) -> Cast {
        let people = self.people.iter().map(|p| self.camera(p.id).is_some());
        let mut places: Vec<bool> = people.collect();
        if let Some((at, _)) = &self.own_place {
            places.insert(*at, false);
        }
        Cast {
            wall: self.front.map(|front| front == Front::Board),
            small: self.small.len(),
            places,
            plus: self.room.can_ring(),
            even: self.even,
        }
    }
}

/// Where everything goes, on the screen but for the scrolling.
struct Targets {
    /// Its places are the people's, without the own one before joining.
    plan: Plan,
    own: Option<Rect>,
    /// Under the circle of someone who sits around the table or alone, which
    /// is not where [`stage::circle`] puts it.
    circles: Option<Vec<Rect>>,
    guests: Vec<Rect>,
    link: Option<Rect>,
    /// The table and the seats, in the room view.
    table: Option<stage::RoomRects>,
    stage: Rect,
}

fn targets(scene: &Scene, area: Rect) -> Targets {
    let mut out = Targets {
        plan: Plan {
            wall: None,
            small: Vec::new(),
            small_in_row: 0,
            places: Vec::new(),
            plus: None,
            row: None,
            scroll: Scroll::No,
        },
        own: None,
        circles: None,
        guests: Vec::new(),
        link: None,
        table: None,
        stage: area,
    };
    let to_screen = |rect: Rect| rect.translate(area.min.to_vec2());
    if scene.alone() {
        let link = !scene.room.conversation();
        let plus = scene.room.can_ring();
        let alone = stage::alone(area.size(), scene.guests.len(), plus, link);
        let own = to_screen(alone.own);
        match scene.own_place {
            Some(_) => out.own = Some(own),
            None => out.plan.places = vec![own],
        }
        out.plan.plus = alone.plus.map(to_screen);
        out.guests = alone.guests.into_iter().map(to_screen).collect();
        out.link = alone.link.map(to_screen);
        return out;
    }
    if let Some(seats) = &scene.seats
        && let Some(rects) =
            stage::room_rects(seats.len(), area.width() as i32, area.height() as i32)
    {
        let seat = |p: &&Person| p.seat.map_or(0, usize::from);
        let seats = scene.people.iter().map(seat);
        out.plan.places = seats.map(|seat| rects.seats[seat].on(area.min)).collect();
        let circles = out.plan.places.iter().copied().map(room_view::circle);
        out.circles = Some(circles.collect());
        out.table = Some(rects);
        return out;
    }
    let mut plan = stage::plan(area.size(), &scene.cast());
    plan.wall = plan.wall.map(to_screen);
    plan.row = plan.row.map(to_screen);
    plan.plus = plan.plus.map(to_screen);
    for rect in plan.small.iter_mut().chain(&mut plan.places) {
        *rect = to_screen(*rect);
    }
    out.own = scene
        .own_place
        .as_ref()
        .map(|(at, _)| plan.places.remove(*at));
    out.plan = plan;
    out
}

/// Whether what the stage shows is moving through somewhere else than its
/// place: it is not cut off at the row's edge then.
fn on_its_way(rect: Rect, target: Rect) -> bool {
    (rect.min - target.min).length() + (rect.max - target.max).length() > 1.0
}

/// Draws the stage into `area`.
pub(super) fn show(ui: &mut Ui, app: &mut AppCtx, room: &Room, area: Rect) {
    let ctx = ui.ctx().clone();
    let mut area = area;
    let (_, hidden) = room.people(prefs::get(&ctx).only_with_picture);
    if let Some(left_out) = chips::LeftOut::new(ui, room.own_picture_hidden, hidden) {
        left_out.paint(ui, area);
        area.max.y -= left_out.height() + stage::GAP;
    }
    area.max = area.max.max(area.min + Vec2::splat(1.0));
    let scene = Scene::of(ui, app, room, area.size());
    debug_assert_eq!(scene.left_out, hidden);
    let to = targets(&scene, area);
    if room.here {
        voices_from(app, &scene, &to, area);
    }

    let frame = ctx.cumulative_frame_nr();
    let mut before: Before = ctx
        .data(|d| d.get_temp::<Before>(before_id()))
        .filter(|b| b.channel == room.channel && b.frame + 1 >= frame)
        .unwrap_or_else(|| Before {
            channel: room.channel,
            opened_with: room.occupants.iter().map(|p| p.id).collect(),
            ..Before::default()
        });
    before.frame = frame;
    let mut drawing = Drawing {
        light: Light {
            room: place::room_light(&ctx, room.channel, room.here),
            voices: place::voices(ui, room.channel, &room.occupants),
        },
        clip: ui.clip_rect(),
        scene: &scene,
        before: &mut before,
        aim: None,
    };

    if let Some(table) = &to.table {
        let seats = scene.seats.as_deref().unwrap_or_default();
        room_view::table(ui, room, seats, area, table);
    }
    if let Some(row) = to.plan.row {
        drawing.beside_the_wall(ui, app, &to.plan);
        scrolled(ui, row, Along(&to.plan), |ui, offset| {
            drawing.leaving_people(ui, app);
            drawing.places(ui, app, &to, offset);
            drawing.in_the_row(ui, app, &to.plan, offset);
            drawing.plus(ui, app, &to.plan, offset);
        });
        drawing.wall(ui, app, &to.plan, Vec2::ZERO);
    } else {
        scrolled(ui, area, Down(&to.plan), |ui, offset| {
            drawing.leaving_people(ui, app);
            drawing.places(ui, app, &to, offset);
            drawing.plus(ui, app, &to.plan, offset);
            drawing.guests(ui, app, &to);
            drawing.small(ui, app, &to.plan, 0..scene.small.len(), offset);
            drawing.wall(ui, app, &to.plan, offset);
        });
    }
    let at_the_wall = scene.front.and_then(|front| match front {
        Front::Picture(id) => Some(id),
        Front::Board => None,
    });
    let aim = drawing.aim.or(at_the_wall);
    ctx.data_mut(|d| {
        d.insert_temp(aim_id(), aim);
        d.insert_temp(before_id(), before);
    });
    if let Some(at) = to.link {
        link_button(ui, app, room, at);
    }
    settle_press(&ctx, room);
    if room.here {
        interrupted(ui, app, area);
    }
}

/// The connection is gone for now: the stage steps back behind the words.
fn interrupted(ui: &Ui, app: &AppCtx, area: Rect) {
    let ctx = ui.ctx();
    let gone = app
        .call
        .with_state(|s| s.status == gelabber_call::CallStatus::Reconnecting);
    let shown = presence(ctx, "stage-interrupted", gone);
    if shown <= 0.0 {
        return;
    }
    let theme = Theme::of(ctx);
    let painter = ui.painter();
    let page = widgets::scroll::surface_of(theme.page_fill());
    painter.rect_filled(ui.clip_rect(), 0.0, page.gamma_multiply(0.8 * shown));
    let ink = theme.c.text.gamma_multiply(shown);
    let width = area.width() - 2.0 * space::S4;
    let said = texts::call_connecting();
    let words = Block::wrapped(ui, said, text::PAGE, ink, width);
    let at = Rect::from_center_size(area.center(), words.size());
    words.paint(painter, at.min);
    let status = ui.interact(at, Id::unique("stage-interrupted"), Sense::hover());
    crate::widgets::announce(&status, egui::Role::Status, said);
}

/// Where each voice comes from, for "Räumlicher Klang" (GEL-194): from the
/// person's place, or from the wall where their camera hangs there.
fn voices_from(app: &AppCtx, scene: &Scene, to: &Targets, area: Rect) {
    let room = scene.room;
    let others = room.occupants.iter().map(|p| p.id);
    let others: Vec<Uuid> = others.filter(|id| Some(*id) != room.me).collect();
    let pan = |rect: Rect| stage::pan_for(rect.translate(-area.min.to_vec2()), area.width());
    let people = scene.people.iter().zip(&to.plan.places);
    let mut places: HashMap<Uuid, f64> = people.map(|(p, rect)| (p.id, pan(*rect))).collect();
    if let (Some(Front::Picture(id)), Some(wall)) = (scene.front, to.plan.wall)
        && id.kind == Kind::Camera
    {
        places.insert(id.user, pan(wall));
    }
    if scene.alone() {
        places.clear();
    }
    app.call.place_voices(&others, &places);
}

/// Which way the content of [`scrolled`] runs on.
enum Way<'a> {
    Down(&'a Plan),
    Along(&'a Plan),
}
use Way::{Along, Down};

/// Shows `content` in `view`, with how far it is scrolled. What glides past
/// the edges is drawn whole, and so is the light around a circle.
fn scrolled(ui: &mut Ui, view: Rect, way: Way, content: impl FnOnce(&mut Ui, Vec2)) {
    let theme = Theme::of(ui.ctx());
    let page = widgets::scroll::surface_of(theme.page_fill());
    let clip = ui.clip_rect();
    let mut inside = ui.new_child(UiBuilder::new().max_rect(view));
    let (scroll, size) = match way {
        Down(plan) => {
            let height = match plan.scroll {
                Scroll::Down(height) => height,
                _ => view.height(),
            };
            let size = vec2(view.width(), height);
            (ScrollArea::vertical().id_salt("stage-down"), size)
        }
        Along(plan) => {
            let width = match plan.scroll {
                Scroll::Along(width) => width,
                _ => view.width(),
            };
            // The wheel has only this way to go here.
            inside.style_mut().always_scroll_the_only_direction = true;
            let size = vec2(width, view.height());
            (ScrollArea::horizontal().id_salt("stage-along"), size)
        }
    };
    let scroll = scroll.auto_shrink([false, false]);
    widgets::scroll::soft(&mut inside, scroll, page, 8.0, |ui| {
        let (whole, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        // What does not run on is not cut off: the light around a circle.
        let room = 32.0
            * vec2(
                if size.x > view.width() { 0.0 } else { 1.0 },
                if size.y > view.height() { 0.0 } else { 1.0 },
            );
        ui.set_clip_rect(view.expand2(room).intersect(clip));
        content(ui, whole.min - view.min);
    });
}

/// "Link kopieren" while nobody else is there.
fn link_button(ui: &mut Ui, app: &mut AppCtx, room: &Room, at: Rect) {
    let button = Button::new(texts::room_copy_link())
        .ghost()
        .small()
        .icon(Icon::Link);
    let width = button.natural_width(ui).min(at.width());
    let at = Rect::from_center_size(at.center(), vec2(width, at.height()));
    if ui.put(at, button).clicked() {
        let path = format!("/s/{}/c/{}", room.server, room.channel);
        let link = app.client.http().url(&path);
        crate::screens::chat::clipboard::copy_place_link(ui.ctx(), &link, app.toasts);
    }
}

/// What a press on a picture does: the first makes it large, or puts the
/// chosen one back, a second at the same spot shows it in full screen.
fn press(ui: &Ui, room: &Room, on: PicId, on_the_wall: bool) {
    let ctx = ui.ctx();
    let call = (room.server, room.channel);
    let now = ctx.input(|i| i.time);
    let pos = ctx.input(|i| i.pointer.interact_pos());
    let last: Option<Press> = ctx.data(|d| d.get_temp(press_id()));
    if let (Some(last), Some(pos)) = (last, pos)
        && now - last.at <= DOUBLE
        && last.pos.distance(pos) < 6.0
    {
        ctx.data_mut(|d| d.remove::<Press>(press_id()));
        fullscreen::open(ctx, last.on);
        return;
    }
    // A Live hangs there without having been chosen, and comes back at once.
    let shrinks = on_the_wall && (on.kind == Kind::Camera || Some(on.user) == room.me);
    if !on_the_wall {
        stage::enlarge(ctx, call, Some(Front::Picture(on)));
    }
    match pos {
        Some(pos) => {
            let press = Press {
                on,
                at: now,
                pos,
                shrinks,
            };
            ctx.data_mut(|d| d.insert_temp(press_id(), press));
        }
        None if shrinks => stage::enlarge(ctx, call, None),
        None => {}
    }
}

/// Puts a picture back beside the wall once its press stayed the only one.
fn settle_press(ctx: &egui::Context, room: &Room) {
    let Some(press) = ctx.data(|d| d.get_temp::<Press>(press_id())) else {
        return;
    };
    let waited = ctx.input(|i| i.time) - press.at;
    if waited <= DOUBLE {
        if press.shrinks {
            let left = Duration::from_secs_f64(DOUBLE - waited + 0.01);
            ctx.request_repaint_after(left);
        }
        return;
    }
    ctx.data_mut(|d| d.remove::<Press>(press_id()));
    if press.shrinks {
        stage::enlarge(ctx, (room.server, room.channel), None);
        ctx.request_repaint();
    }
}

/// How a picture is there: at the wall, or beside it and in someone's place.
#[derive(Clone, Copy)]
struct Hung {
    target: Rect,
    place: Place,
    offset: Vec2,
}

struct Drawing<'a, 'r> {
    scene: &'a Scene<'r>,
    light: Light,
    /// The page's clip, for what glides over the edge of the row.
    clip: Rect,
    before: &'a mut Before,
    aim: Option<PicId>,
}

/// How much of a picture is there: a running one stands as the stage opens.
fn picture_share(ctx: &egui::Context, pic: PicId, on: bool) -> f32 {
    let seconds = if on {
        motion::SMALL
    } else {
        motion::SMALL_EXIT
    };
    toggled_in(ctx, ("stage-picture-on", pic), on, seconds)
}

impl Drawing<'_, '_> {
    /// A `ui` for something at `rect` that belongs at `target`: cut off with
    /// the row it scrolls in, but whole on its way there.
    fn on_stage(&self, ui: &mut Ui, shown: f32, rect: Rect, target: Rect) -> Ui {
        let mut on = place::child(ui, shown);
        if on_its_way(rect, target) {
            on.set_clip_rect(self.clip);
        }
        on
    }

    /// How much of someone's place is there.
    fn share(&self, ctx: &egui::Context, user: Uuid, on: bool) -> f32 {
        if self.before.opened_with.contains(&user) {
            let seconds = if on {
                motion::SMALL
            } else {
                motion::SMALL_EXIT
            };
            toggled_in(ctx, ("stage-person", user), on, seconds)
        } else {
            presence(ctx, ("stage-person", user), on)
        }
    }

    /// Whoever is no longer there fades out where they were, under the rest.
    fn leaving_people(&mut self, ui: &mut Ui, app: &AppCtx) {
        let ctx = ui.ctx().clone();
        let here = |user: Uuid| self.scene.people.iter().any(|p| p.id == user);
        let gone = self.before.people.iter().filter(|(id, _)| !here(**id));
        let gone: Vec<(Uuid, Person, At)> =
            gone.map(|(id, (p, at))| (*id, p.clone(), *at)).collect();
        for (user, person, at) in gone {
            let shown = self.share(&ctx, user, false);
            if shown > 0.0 {
                let at = At { shown, ..at };
                place::paint(ui, app, &person, at, self.light);
            } else {
                self.before.people.remove(&user);
                self.before.opened_with.remove(&user);
            }
            for kind in [Kind::Camera, Kind::Live] {
                self.ended(ui, PicId { user, kind }, None);
            }
        }
    }

    /// A picture that is not there, or no longer: it goes back to `home`, the
    /// circle it came from, and fades out on the way.
    fn ended(&mut self, ui: &mut Ui, pic: PicId, home: Option<Rect>) {
        let ctx = ui.ctx().clone();
        let own = Some(pic.user) == self.scene.room.me;
        let seconds = match pic.kind {
            // Nothing of it is on its way: the next one starts at its home.
            _ if !self.before.pictures.contains_key(&pic) => 0.0,
            Kind::Live if own => motion::SMALL,
            _ => motion::STAGE,
        };
        // The own ones come from where they were turned on, and a Live goes
        // back into its button.
        let home = home.map(|home| match pic.kind {
            Kind::Live if own => call_bar::live_button(&ctx).unwrap_or(home),
            Kind::Camera if own => camera_preview::left(&ctx).unwrap_or(home),
            _ => home,
        });
        let home = home.map(|home| moved_rect(&ctx, ("stage-picture", pic), home, seconds));
        let share = picture_share(&ctx, pic, false);
        if share <= 0.0 {
            self.before.pictures.remove(&pic);
            return;
        }
        let Some(last) = self.before.pictures.get(&pic) else {
            return;
        };
        let fit = match pic.kind {
            Kind::Live => Fit::Contain,
            Kind::Camera => Fit::Cover,
        };
        let mut on = place::child(ui, share);
        if own {
            on.set_clip_rect(ctx.content_rect());
        }
        let rect = home.unwrap_or(last.at);
        tile::leaving(&on, pic, &last.frame, rect, last.radius, fit, last.mirror);
    }

    /// Everyone at their place, and the cameras that are not on the wall.
    fn places(&mut self, ui: &mut Ui, app: &mut AppCtx, to: &Targets, offset: Vec2) {
        let ctx = ui.ctx().clone();
        let scene = self.scene;
        let circles = |i: usize, place: Rect| match &to.circles {
            Some(circles) => circles[i],
            None => stage::circle(place),
        };
        // Around the table seat by seat, the free ones too: so the keyboard
        // goes.
        let seats = scene.seats.as_deref().zip(to.table.as_ref());
        let order: Vec<Result<usize, usize>> = match seats {
            Some((seats, _)) => seats
                .iter()
                .zip(0..)
                .map(|(p, seat)| p.ok_or(seat))
                .collect(),
            None => (0..scene.people.len()).map(Ok).collect(),
        };
        for next in order {
            let i = match (next, seats) {
                (Ok(person), _) => person,
                (Err(seat), Some((_, table))) => {
                    let rect = table.seats[seat].on(to.stage.min);
                    room_view::free_seat(ui, app, scene.room, seat, rect);
                    continue;
                }
                (Err(_), None) => continue,
            };
            if scene.own_place.as_ref().is_some_and(|(at, _)| *at == i) {
                self.own_place(ui, app, to, offset);
            }
            let person = scene.people[i];
            let place = to.plan.places[i];
            let circle = circles(i, place);
            let camera = scene.camera(person.id);
            let at = self.at(&ctx, person.id, place, circle, offset);
            let at = At {
                shown: self.share(&ctx, person.id, true),
                picture: toggled_in(
                    &ctx,
                    ("stage-in-place", person.id),
                    camera.is_some(),
                    motion::SMALL,
                ),
                seat: to.table.is_some(),
                ..at
            };
            let mut on = self.on_stage(ui, 1.0, at.place, place.translate(offset));
            place::person(&mut on, app, scene.room.server, person, at, self.light);
            self.before
                .people
                .insert(person.id, ((*person).clone(), at));
            let id = |kind| PicId {
                user: person.id,
                kind,
            };
            if let Some(camera) = camera {
                let hung = Hung {
                    target: place,
                    place: Place::Stage,
                    offset,
                };
                self.picture(ui, app, camera, hung);
            } else if !scene.room.cameras.iter().any(|p| p.id.user == person.id) {
                self.ended(ui, id(Kind::Camera), Some(circle));
            }
            if !scene.lives.iter().any(|p| p.id.user == person.id) {
                self.ended(ui, id(Kind::Live), Some(circle));
            }
        }
        let last = scene.people.len();
        if scene.own_place.as_ref().is_some_and(|(at, _)| *at == last) {
            self.own_place(ui, app, to, offset);
        }
    }

    /// The own place before joining, which joins.
    fn own_place(&self, ui: &mut Ui, app: &mut AppCtx, to: &Targets, offset: Vec2) {
        let (Some((_, own)), Some(place)) = (&self.scene.own_place, to.own) else {
            return;
        };
        let ctx = ui.ctx().clone();
        let at = self.at(&ctx, own.id, place, stage::circle(place), offset);
        let mut on = self.on_stage(ui, 1.0, at.place, place.translate(offset));
        if place::own(&mut on, app, at, own) {
            session::join(&ctx, app, self.scene.room.server, self.scene.room.channel);
        }
    }

    /// Where someone's place and circle are in this frame.
    fn at(&self, ctx: &egui::Context, user: Uuid, place: Rect, circle: Rect, offset: Vec2) -> At {
        let place = moved_rect(ctx, ("stage-place", user), place, motion::STAGE);
        let circle = moved_rect(ctx, ("stage-circle", user), circle, motion::STAGE);
        At {
            place: place.translate(offset),
            circle: circle.translate(offset),
            shown: 1.0,
            picture: 0.0,
            seat: false,
        }
    }

    /// Whoever could come, under the own place.
    fn guests(&mut self, ui: &mut Ui, app: &mut AppCtx, to: &Targets) {
        let ctx = ui.ctx().clone();
        for (guest, place) in self.scene.guests.iter().zip(&to.guests) {
            let at = self.at(&ctx, guest.id, *place, stage::circle(*place), Vec2::ZERO);
            let at = At {
                shown: presence(&ctx, ("stage-guest", guest.id), true),
                ..at
            };
            if place::invite(ui, app, at, guest)
                && let Some(from) = &self.scene.candidates
            {
                from.ring(app, guest.id);
            }
        }
    }

    /// "Mitglieder anrufen" after the last place.
    fn plus(&mut self, ui: &mut Ui, app: &AppCtx, plan: &Plan, offset: Vec2) {
        let Some(target) = plan.plus else { return };
        let ctx = ui.ctx().clone();
        let at = moved_rect(&ctx, "stage-plus", target, motion::STAGE).translate(offset);
        let shown = presence(&ctx, "stage-plus", true);
        let mut on = self.on_stage(ui, 1.0, at, target.translate(offset));
        if place::plus(&mut on, at, shown) {
            ring::open(&ctx, app, self.scene.room.server, self.scene.room.channel);
        }
    }

    fn beside_the_wall(&mut self, ui: &mut Ui, app: &mut AppCtx, plan: &Plan) {
        let beside = plan.small.len() - plan.small_in_row;
        self.small(ui, app, plan, 0..beside, Vec2::ZERO);
    }

    fn in_the_row(&mut self, ui: &mut Ui, app: &mut AppCtx, plan: &Plan, offset: Vec2) {
        let all = plan.small.len();
        self.small(ui, app, plan, all - plan.small_in_row..all, offset);
    }

    /// Those of the small pictures.
    fn small(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        plan: &Plan,
        which: std::ops::Range<usize>,
        offset: Vec2,
    ) {
        for i in which {
            let hung = Hung {
                target: plan.small[i],
                place: Place::Stage,
                offset,
            };
            self.hang(ui, app, self.scene.small[i], hung);
        }
    }

    /// What is on the wall, over everything that glides away from there.
    fn wall(&mut self, ui: &mut Ui, app: &mut AppCtx, plan: &Plan, offset: Vec2) {
        let (Some(front), Some(target)) = (self.scene.front, plan.wall) else {
            self.board_gone(ui, app);
            return;
        };
        let place = if self.scene.even {
            Place::Stage
        } else {
            Place::Wall
        };
        let hung = Hung {
            target,
            place,
            offset,
        };
        self.hang(ui, app, front, hung);
        self.board_gone(ui, app);
    }

    fn hang(&mut self, ui: &mut Ui, app: &mut AppCtx, item: Front, hung: Hung) {
        match item {
            Front::Board => self.board(ui, app, hung),
            Front::Picture(id) => {
                let scene = self.scene;
                let pictures = scene.lives.iter().chain(&scene.room.cameras);
                if let Some(pic) = pictures.clone().find(|p| p.id == id) {
                    self.picture(ui, app, pic, hung);
                }
            }
        }
    }

    fn picture(&mut self, ui: &mut Ui, app: &mut AppCtx, pic: &Picture, hung: Hung) {
        let ctx = ui.ctx().clone();
        let room = self.scene.room;
        let target = hung.target.translate(hung.offset);
        let rect = moved_rect(&ctx, ("stage-picture", pic.id), hung.target, motion::STAGE);
        let rect = rect.translate(hung.offset);
        let share = picture_share(&ctx, pic.id, true);
        let person = room.person(pic.id.user);
        let radius = egui::lerp(
            rect.height().min(rect.width()) / 2.0..=Theme::of(&ctx).radius.lg,
            share,
        );
        let shown = Shown {
            place: hung.place,
            rect,
            target,
            radius,
        };
        let entered = person.map_or(1.0, |p| self.share(&ctx, p.id, true));
        let mut on = self.on_stage(ui, share * entered, rect, target);
        if Some(pic.id.user) == room.me && on_its_way(rect, target) {
            on.set_clip_rect(ctx.content_rect());
        }
        if !room.here {
            self.live_outside(&mut on, app, pic, person, shown);
            return;
        }
        let live = pic.id.kind == Kind::Live;
        let count = live.then(|| watchers::count(room, pic.id.user));
        let out = tile::picture(&mut on, app, pic, person, shown, count);
        if on.rect_contains_pointer(rect) {
            self.aim = Some(pic.id);
        }
        if out.fullscreen {
            fullscreen::open(&ctx, pic.id);
        } else if out.pressed {
            let on_the_wall = self.scene.front == Some(Front::Picture(pic.id));
            press(&on, room, pic.id, on_the_wall && !self.scene.even);
        }
        if let Some(act) = out.act {
            tile::act(&ctx, app.call, pic, act);
        }
        let frame = pic.key.and_then(|key| app.call.frame(key));
        match frame.filter(|_| !live || pic.own || pic.watching) {
            Some(frame) => {
                let last = Last {
                    frame,
                    mirror: pic.mirror,
                    at: rect,
                    radius,
                };
                self.before.pictures.insert(pic.id, last);
            }
            None => {
                self.before.pictures.remove(&pic.id);
            }
        }
    }

    /// A Live before joining: its preview, and the way in with it.
    fn live_outside(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        pic: &Picture,
        person: Option<&Person>,
        shown: Shown,
    ) {
        let room = self.scene.room;
        let live = (room.server, room.channel, pic.id.user);
        let preview = live_preview::texture(ui.ctx(), app.client, live);
        let words = if room.elsewhere {
            texts::room_switch_here()
        } else {
            texts::room_join_watch()
        };
        let join = room.allowed.then_some(words);
        if tile::outside_live(ui, preview.as_ref(), pic, person, shown, join) {
            let join = session::Join {
                watch: Some(vec![pic.id.user]),
                ..session::Join::new(room.server, room.channel)
            };
            session::ask(ui.ctx(), app, join);
        }
    }

    /// The whiteboard: to draw on at the wall, else small.
    fn board(&mut self, ui: &mut Ui, app: &mut AppCtx, hung: Hung) {
        let ctx = ui.ctx().clone();
        let room = self.scene.room;
        let target = hung.target.translate(hung.offset);
        let rect = moved_rect(&ctx, "stage-board", hung.target, motion::STAGE);
        let rect = rect.translate(hung.offset);
        let shown = presence(&ctx, "stage-board", true);
        let mut on = self.on_stage(ui, shown, rect, target);
        self.before.board = Some(rect);
        let call = (room.server, room.channel);
        if hung.place == Place::Wall {
            if whiteboard::on_stage(&mut on, app, room.server, rect) {
                stage::show_board(&ctx, call, false);
            }
        } else if whiteboard::small(&mut on, app, room.server, rect) {
            stage::enlarge(&ctx, call, Some(Front::Board));
        }
    }

    /// The whiteboard was closed: it fades out where it was.
    fn board_gone(&mut self, ui: &mut Ui, app: &mut AppCtx) {
        if self.scene.board {
            return;
        }
        let shown = presence(ui.ctx(), "stage-board", false);
        match self.before.board {
            Some(rect) if shown > 0.0 => {
                let mut on = place::child(ui, shown);
                whiteboard::picture(&mut on, app, self.scene.room.server, rect);
            }
            _ => self.before.board = None,
        }
    }
}
