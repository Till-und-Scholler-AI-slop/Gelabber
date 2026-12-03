//! The floating view (web voice/FloatingLive.tsx, FloatingLiveHost.tsx,
//! floatingLive.ts and floating.css; GEL-147): while the call's page is not
//! on screen, the Live this client watches stays in view in a corner of the
//! main window, and the own Live shows there as a preview. A bar over the
//! picture has "Zurück zum Anruf", the corner and "Schließen"; the bar is
//! also the handle to drag the view into another corner.
//!
//! The picture is the stage's tile ([`tile::picture`]) of the same video:
//! it draws the call's one decoded picture of that key
//! (`gelabber_call::Call::frame`), and the view exists only while the stage
//! does not draw it. A Live in a window of its own is in view there, so it
//! does not float as well.
//!
//! "Schließen" hides the picture only: the watch and its sound stay. The
//! view comes back with the next Live, or once the call's page was shown.

use egui::{Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::{self, Picture, Room};
use super::stage::{self, PicId};
use super::tile::{self, Place};
use super::{video, window};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::route::Route;
use crate::screens::layout::HEADER_HEIGHT;
use crate::screens::settings::prefs;
use crate::theme::{Theme, control, corner};
use crate::widgets::{Button, IconButton};

/// Where the view sits in its room (`FloatCorner`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    #[default]
    BottomRight,
    BottomLeft,
}

impl Corner {
    /// Clockwise (`FLOAT_CORNERS`).
    const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomRight,
        Corner::BottomLeft,
    ];

    /// As the device settings keep it, in the web's words.
    pub fn key(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomRight => "bottom-right",
            Self::BottomLeft => "bottom-left",
        }
    }

    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.key() == key)
            .unwrap_or_default()
    }

    /// `nextCorner`: the next one clockwise, for the button.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    fn top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    fn left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }
}

/// floating.css: the room's distance from the page's sides, and from the
/// header and the composer.
const INSET_X: f32 = 16.0;
const INSET_Y: f32 = 12.0;
/// `.live-float`: 1px border, 3px padding, 3px between bar and picture.
const BORDER: f32 = 1.0;
const PAD: f32 = 3.0;
/// The bar: a small button's height.
const BAR: f32 = control::SM;
/// `clamp(240px, 30vw, 360px)`: at 240 the bar has room for its words.
const WIDTH: (f32, f32, f32) = (240.0, 0.3, 360.0);

/// The view's room in `page` (the column between the sidebar and the
/// member list, above the call bar): under the header and above the
/// composer, where the page has one. The view never leaves it, so in no
/// corner does it cover the composer.
pub fn room_rect(page: Rect, composer: Option<Rect>) -> Rect {
    let floor = composer.map_or(page.bottom(), |c| c.top().min(page.bottom()));
    let min = pos2(page.left() + INSET_X, page.top() + HEADER_HEIGHT + INSET_Y);
    let max = pos2(page.right() - INSET_X, floor - INSET_Y);
    Rect::from_min_max(min, max.max(min))
}

/// The view in `corner` of `room`: a third of the window wide, between a
/// phone's and a desktop's size, its picture 16:9 under the bar. A room
/// too small for that makes the view narrower, then the picture lower.
pub fn place(room: Rect, corner: Corner, window_width: f32) -> Rect {
    let width = (window_width * WIDTH.1)
        .clamp(WIDTH.0, WIDTH.2)
        .min(room.width())
        .round();
    let frame = 2.0 * (BORDER + PAD);
    let picture = ((width - frame).max(0.0) * 9.0 / 16.0).round();
    let height = (frame + BAR + PAD + picture).min(room.height());
    let x = if corner.left() {
        room.left()
    } else {
        room.right() - width
    };
    let y = if corner.top() {
        room.top()
    } else {
        room.bottom() - height
    };
    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

/// `nearestCorner`: the corner of `room` a view dropped with its centre at
/// `center` snaps to.
pub fn nearest(center: Pos2, room: Rect) -> Corner {
    match (center.y < room.center().y, center.x < room.center().x) {
        (true, true) => Corner::TopLeft,
        (true, false) => Corner::TopRight,
        (false, true) => Corner::BottomLeft,
        (false, false) => Corner::BottomRight,
    }
}

/// `floatingLives`: the Lives the view can show, in the stage's order: the
/// Lives of others that play here, whoever went live first in front, then
/// the own Live.
pub fn lives(room: &Room) -> Vec<Picture> {
    if !room.here {
        return Vec::new();
    }
    let watched = room.shares.iter().filter(|p| !p.own && p.watching);
    let own = room.shares.iter().filter(|p| p.own);
    watched.chain(own).cloned().collect()
}

/// `floatingLiveOf`: the Live pinned on the stage, else the first.
pub fn live_of(lives: &[Picture], pinned: Option<PicId>) -> Option<Picture> {
    lives
        .iter()
        .find(|p| Some(p.id) == pinned)
        .or(lives.first())
        .cloned()
}

#[derive(Clone, Copy, Default)]
struct Float {
    /// Whose Live the view was closed on.
    closed: Option<Uuid>,
    /// How far the view is dragged from its corner, while it is.
    drag: Option<Vec2>,
}

fn id() -> Id {
    Id::unique("gelabber-voice-floating")
}

fn load(ctx: &egui::Context) -> Float {
    ctx.data(|d| d.get_temp(id())).unwrap_or_default()
}

fn store(ctx: &egui::Context, float: Float) {
    ctx.data_mut(|d| d.insert_temp(id(), float));
}

/// No call: the next one starts with nothing closed.
fn forget(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Float>(id()));
}

/// The floating view over `page`, the shell's page column of this pass;
/// called after the page drew, so its composer is known.
pub fn show(ui: &mut Ui, app: &mut AppCtx, route: &Route, page: Rect) {
    let ctx = ui.ctx().clone();
    let Some(call) = app.call.with_state(session::joined) else {
        forget(&ctx);
        return;
    };
    let Some(room) = session::room(app, call.0, call.1) else {
        return;
    };
    let pinned = stage::choices(&ctx, call, Some(call)).pinned;
    draw(ui, app, &room, on_call_page(route, call.1), pinned, page);
}

/// Whether `route` is the page of the call's `channel`, where the stage
/// has the pictures.
fn on_call_page(route: &Route, channel: Uuid) -> bool {
    matches!(route, Route::Channel(_, shown) if *shown == channel)
}

/// [`show`] for the call's `room` (tests build it by hand).
pub(super) fn draw(
    ui: &mut Ui,
    app: &mut AppCtx,
    room: &Room,
    on_call_page: bool,
    pinned: Option<PicId>,
    page: Rect,
) {
    let ctx = ui.ctx().clone();
    let all = lives(room);
    let mut float = load(&ctx);
    // "Schließen" lasts until that Live ends or the call's page was shown.
    if float
        .closed
        .is_some_and(|owner| on_call_page || !all.iter().any(|p| p.id.user == owner))
    {
        float.closed = None;
    }
    let shown: Vec<Picture> = all
        .into_iter()
        .filter(|p| !p.key.is_some_and(|k| window::is_open(&ctx, k)))
        .collect();
    let pic = live_of(&shown, pinned).filter(|p| !on_call_page && float.closed != Some(p.id.user));
    let Some(pic) = pic else {
        float.drag = None;
        store(&ctx, float);
        video::unprefer(&ctx, app.call);
        return;
    };
    let at = Corner::parse(&prefs::get(&ctx).live_float_corner);
    let bounds = room_rect(page, crate::toasts::composer(&ctx));
    let rect =
        place(bounds, at, ctx.content_rect().width()).translate(float.drag.unwrap_or_default());
    let mut back = false;
    let mut next = None;
    // Over the page and the call bar's level, under popovers, dialogs and
    // toasts (all in the foreground).
    egui::Area::new(id())
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(&ctx, |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            let painter = ui.painter().clone();
            painter.add(theme.shadow_2.as_shape(rect, corner(theme.radius.lg)));
            painter.rect_filled(rect, corner(theme.radius.lg), c.elevated);
            painter.rect_stroke(
                rect,
                corner(theme.radius.lg),
                Stroke::new(BORDER, c.border),
                StrokeKind::Inside,
            );
            // The view takes the pointer from the page under it: the area
            // is as large as the view, and a press on it is the view's.
            ui.allocate_rect(rect, Sense::click()).widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Region, true, texts::float_label())
            });
            let inner = rect.shrink(BORDER + PAD);
            let bar = Rect::from_min_size(inner.min, vec2(inner.width(), BAR));
            // The bar between its buttons is the handle.
            let handle = ui.interact(bar, id().with("bar"), Sense::drag());
            if handle.dragged() {
                float.drag = Some(float.drag.unwrap_or_default() + handle.drag_delta());
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if handle.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if handle.drag_stopped() {
                next = Some(nearest(rect.center(), bounds));
                float.drag = None;
            }
            let close = Rect::from_center_size(
                pos2(bar.right() - control::XS / 2.0, bar.center().y),
                Vec2::splat(control::XS),
            );
            let moving = close.translate(vec2(-(control::XS + 2.0), 0.0));
            let label = texts::float_back();
            let button = Button::new(label).ghost().small().icon(Icon::Speaker);
            let width = button
                .natural_width(ui)
                .min((moving.left() - 12.0 - bar.left()).max(0.0));
            if width > 0.0 {
                let place = Rect::from_min_size(bar.min, vec2(width, BAR));
                back = ui.put(place, button.width(width)).clicked();
            }
            if ui
                .put(
                    moving,
                    IconButton::new(Icon::Layout, texts::float_move())
                        .size(control::XS)
                        .icon_size(15.0),
                )
                .clicked()
            {
                next = Some(at.next());
            }
            if ui
                .put(
                    close,
                    IconButton::new(Icon::Close, gelabber_i18n::common::close())
                        .size(control::XS)
                        .icon_size(15.0),
                )
                .clicked()
            {
                float.closed = Some(pic.id.user);
            }
            // The picture gives way when the room is short; the bar stays.
            let picture = Rect::from_min_max(
                pos2(inner.left(), bar.bottom() + PAD),
                inner.max.max(pos2(inner.left(), bar.bottom() + PAD)),
            );
            let key = pic.key.filter(|_| picture.height() >= 1.0);
            // The page's tiles of this Live leave its request to the view.
            match key {
                Some(key) => video::prefer(ui.ctx(), key),
                None => video::unprefer(ui.ctx(), app.call),
            }
            if picture.height() < 1.0 {
                return;
            }
            // Whose Live it is, for a screen reader (the web's `aria-label`).
            ui.interact(picture, id().with("picture"), Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &pic.label));
            let mut tile_ui = ui.new_child(UiBuilder::new().max_rect(picture));
            let out = tile::picture(
                &mut tile_ui,
                app,
                picture,
                &pic,
                room.person(pic.id.user),
                Place::Float,
                false,
                false,
                1.0,
                None,
            );
            if let Some(on) = out.watch {
                app.call.watch(pic.id.user, on);
            }
            if let Some(mode) = out.view_mode {
                app.call.set_view_mode(pic.id.user, mode);
            }
        });
    store(&ctx, float);
    if let Some(next) = next
        && next != at
    {
        prefs::update(&ctx, |p| p.live_float_corner = next.key().into());
    }
    if back {
        app.nav
            .navigate_route(&Route::Channel(room.server, room.channel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Rect {
        // Beside a 288px sidebar, above a 56px call bar.
        Rect::from_min_max(pos2(288.0, 0.0), pos2(1280.0, 744.0))
    }

    /// The view lies inside its room in every corner, and the room ends
    /// above the composer: a draft that grows pushes the view up or makes
    /// it smaller, it never ends up under it.
    #[test]
    fn the_view_stays_in_its_room_above_the_composer() {
        for composer_top in [680.0, 420.0, 180.0, 80.0] {
            let composer = Rect::from_min_max(pos2(288.0, composer_top), pos2(1280.0, 744.0));
            let room = room_rect(page(), Some(composer));
            assert!(room.bottom() <= composer_top - 12.0 || room.height() == 0.0);
            assert_eq!(room.top(), 52.0 + 12.0);
            for corner in Corner::ALL {
                let view = place(room, corner, 1280.0);
                assert!(
                    room.contains_rect(view),
                    "{corner:?} with the composer at {composer_top}: {view:?} in {room:?}"
                );
            }
        }
        // Room enough: 360 wide, the bar and a 16:9 picture.
        let room = room_rect(
            page(),
            Some(Rect::from_min_max(pos2(288.0, 680.0), page().max)),
        );
        let view = place(room, Corner::BottomRight, 1280.0);
        assert_eq!(view.size(), vec2(360.0, 8.0 + 32.0 + 3.0 + 198.0));
        assert_eq!(view.right_bottom(), pos2(1280.0 - 16.0, 680.0 - 12.0));
        // Without a composer the room ends above the call bar.
        let view = place(room_rect(page(), None), Corner::BottomLeft, 1280.0);
        assert_eq!(view.left_bottom(), pos2(288.0 + 16.0, 744.0 - 12.0));
        // A narrow window: a phone's size.
        assert_eq!(place(room, Corner::TopLeft, 500.0).width(), 240.0);
    }

    /// The stage has the pictures on the call's own page only: another
    /// channel's page, the overview and the pages outside a server show
    /// the view.
    #[test]
    fn only_the_calls_own_page_has_no_view() {
        let (server, sofa, kino) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        assert!(on_call_page(&Route::Channel(server, sofa), sofa));
        assert!(!on_call_page(&Route::Channel(server, kino), sofa));
        assert!(!on_call_page(&Route::Server(server), sofa));
        assert!(!on_call_page(&Route::Dms, sofa));
    }

    #[test]
    fn a_dropped_view_snaps_to_the_nearest_corner() {
        let room = Rect::from_min_max(pos2(300.0, 60.0), pos2(1100.0, 660.0));
        assert_eq!(nearest(pos2(320.0, 80.0), room), Corner::TopLeft);
        assert_eq!(nearest(pos2(1000.0, 80.0), room), Corner::TopRight);
        assert_eq!(nearest(pos2(320.0, 600.0), room), Corner::BottomLeft);
        assert_eq!(nearest(pos2(1000.0, 600.0), room), Corner::BottomRight);
        // Left of the room's middle (700), although right of the window's.
        assert_eq!(nearest(pos2(690.0, 600.0), room), Corner::BottomLeft);
    }

    #[test]
    fn the_button_goes_round_clockwise_and_the_setting_reads_back() {
        assert_eq!(Corner::BottomRight.next(), Corner::BottomLeft);
        assert_eq!(Corner::BottomLeft.next(), Corner::TopLeft);
        assert_eq!(Corner::TopLeft.next(), Corner::TopRight);
        assert_eq!(Corner::TopRight.next(), Corner::BottomRight);
        for corner in Corner::ALL {
            assert_eq!(Corner::parse(corner.key()), corner);
        }
        assert_eq!(Corner::parse("somewhere"), Corner::BottomRight);
    }
}
