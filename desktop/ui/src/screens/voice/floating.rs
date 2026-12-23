//! The floating view (web voice/FloatingLive.tsx, FloatingLiveHost.tsx,
//! floatingLive.ts and floating.css; GEL-147): while the call's page is not
//! on screen, the Live this client watches stays in view in a corner of the
//! main window. A bar over the picture has "Zurück zu Sofa", whose Live it
//! is, with several Lives the step between them, the corner and size, and
//! "Ausblenden"; the bar's free space is the handle to drag the view into
//! another corner, and a press on the picture goes back to the call. It
//! comes in, glides to a new corner or size and leaves on "Ausblenden" as
//! the web's does, at once under less motion. A Live that ends in it says
//! so in a toast.
//!
//! The picture is the stage's tile ([`tile::picture`]) of the same video:
//! it draws the call's one decoded picture of that key
//! (`gelabber_call::Call::frame`), and the view exists only while the stage
//! does not draw it. A Live in a window of its own is in view there, so it
//! does not float as well. The own Live does not float: the call bar says
//! it runs.
//!
//! "Ausblenden" hides the picture only: the watch and its sound stay. It
//! lasts for that Live; "Bild einblenden" (the header's Live pill, the call
//! bar's stream sound) brings it back. The voice settings turn the view off
//! (`live_float`).

use egui::{Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::{self, Picture, Room};
use super::stage::{self, PicId};
use super::tile::{self, Place};
use super::{video, window};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::route::Route;
use crate::screens::layout::HEADER_HEIGHT;
use crate::screens::settings::prefs;
use crate::screens::shell::common;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner, motion};
use crate::widgets::{IconButton, Popover};

/// Where the view sits in its room (`FloatCorner`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    /// Over older messages, beside the header's Live pill.
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    /// `FLOAT_CORNERS`, as the menu lists them.
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    /// As the device settings keep it, in the web's words.
    pub fn key(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }

    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.key() == key)
            .unwrap_or_default()
    }

    fn label(self) -> &'static str {
        match self {
            Self::TopLeft => texts::float_corner_top_left(),
            Self::TopRight => texts::float_corner_top_right(),
            Self::BottomLeft => texts::float_corner_bottom_left(),
            Self::BottomRight => texts::float_corner_bottom_right(),
        }
    }

    fn top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    fn left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }
}

/// The view's two widths (`FloatSize`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    /// A third of the window, between a phone's and a desktop's size.
    #[default]
    Small,
    /// Half of it, up to 640px, for a shared screen's text.
    Large,
}

impl Size {
    pub const ALL: [Size; 2] = [Size::Small, Size::Large];

    pub fn key(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Large => "large",
        }
    }

    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == key)
            .unwrap_or_default()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Small => texts::float_size_small(),
            Self::Large => texts::float_size_large(),
        }
    }

    /// `clamp(240px, 30vw, 360px)` or `clamp(240px, 50vw, 640px)`: at 240
    /// the bar has room for its words.
    fn width(self) -> (f32, f32, f32) {
        match self {
            Self::Small => (240.0, 0.3, 360.0),
            Self::Large => (240.0, 0.5, 640.0),
        }
    }
}

/// floating.css: the room's distance from the page's sides, and from the
/// header and the typing line.
const INSET_X: f32 = 16.0;
const INSET_Y: f32 = 12.0;
/// `.live-float`: 1px border, 3px padding, 3px between bar and picture.
const BORDER: f32 = 1.0;
const PAD: f32 = 3.0;
/// The bar: a small button's height.
const BAR: f32 = control::SM;
/// Between the stepper's buttons and its words.
const STEP_GAP: f32 = 2.0;

/// The view's room in `page` (the column between the sidebar and the
/// member list, above the call bar): under the header and above `floor`,
/// the typing line on a conversation's page or the toasts over the call
/// bar elsewhere. The view never leaves it, so in no corner does it cover
/// the composer, the typing line or a toast.
pub fn room_rect(page: Rect, floor: f32) -> Rect {
    let floor = floor.min(page.bottom());
    let min = pos2(page.left() + INSET_X, page.top() + HEADER_HEIGHT + INSET_Y);
    let max = pos2(page.right() - INSET_X, floor - INSET_Y);
    Rect::from_min_max(min, max.max(min))
}

/// The room of a view in `corner`: in a top corner it starts under the
/// new-message toasts at the top right while they show (`bottom`), as the
/// web's does under `--lr-message-toasts`.
pub fn under_message_toasts(room: Rect, corner: Corner, bottom: Option<f32>) -> Rect {
    match bottom {
        Some(bottom) if corner.top() => {
            let mut room = room;
            room.min.y = room.min.y.max((bottom + INSET_Y).ceil()).min(room.max.y);
            room
        }
        _ => room,
    }
}

/// The room of a view in `corner` clear of what else the page keeps in
/// that corner (`floating.css`): in the top right, a voice channel's new
/// message card (`--lr-voice-chat-preview`); in a bottom corner, a
/// settings page's "unsaved changes" bar wherever it stands, stuck to the
/// bottom of a long form or under a short one (`--live-float-save-bar`).
pub fn clear_of(room: Rect, corner: Corner, preview: Option<Rect>, save_bar: Option<Rect>) -> Rect {
    let mut room = room;
    if corner == Corner::TopRight
        && let Some(card) = preview
    {
        room.min.y = room
            .min
            .y
            .max((card.bottom() + INSET_Y).ceil())
            .min(room.max.y);
    }
    if !corner.top()
        && let Some(bar) = save_bar
    {
        room.max.y = room.max.y.min(bar.top() - INSET_Y).max(room.min.y);
    }
    room
}

fn claim_id(what: &'static str) -> Id {
    Id::unique(("gelabber-voice-floating-claim", what))
}

fn claim(ctx: &egui::Context, what: &'static str, rect: Rect) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(claim_id(what), (rect, pass)));
}

fn claimed(ctx: &egui::Context, what: &'static str) -> Option<Rect> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(Rect, u64)>(claim_id(what)))
        .filter(|(_, at)| *at == pass)
        .map(|(rect, _)| rect)
}

/// A voice channel's stage, each pass it shows a new message's card
/// (chat.rs `preview`): a view in the top right starts under it.
pub fn set_chat_preview(ctx: &egui::Context, card: Rect) {
    claim(ctx, "chat-preview", card);
}

/// A settings page, each pass its "unsaved changes" bar shows (card.rs):
/// a view in a bottom corner ends above it.
pub fn set_save_bar(ctx: &egui::Context, bar: Rect) {
    claim(ctx, "save-bar", bar);
}

/// Where the room ends this pass: above the typing line the page published
/// ([`set_floor`]); else above the composer or the bottom of the page, and
/// above the toasts there.
fn floor(ctx: &egui::Context, page: Rect) -> f32 {
    if let Some(page) = page_floor(ctx) {
        return page.typing_top;
    }
    let floor = crate::toasts::composer(ctx).map_or(page.bottom(), |c| c.top());
    crate::toasts::stack_top(ctx).map_or(floor, |top| floor.min(top))
}

/// The view in `corner` of `room`: its picture 16:9 under the bar. A room
/// too small for that makes the view narrower, then the picture lower.
pub fn place(room: Rect, corner: Corner, size: Size, window_width: f32) -> Rect {
    let (min, share, max) = size.width();
    let width = (window_width * share)
        .clamp(min, max)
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
/// Lives of others that play here, whoever went live first in front.
pub fn lives(room: &Room) -> Vec<Picture> {
    if !room.here {
        return Vec::new();
    }
    room.shares
        .iter()
        .filter(|p| !p.own && p.watching)
        .cloned()
        .collect()
}

/// `floatingLiveOf`: the one the viewer stepped to in the view, else the
/// Live pinned on the stage, else the first.
pub fn live_of(lives: &[Picture], pinned: Option<PicId>, chosen: Option<Uuid>) -> Option<Picture> {
    lives
        .iter()
        .find(|p| Some(p.id.user) == chosen)
        .or_else(|| lives.iter().find(|p| Some(p.id) == pinned))
        .or(lives.first())
        .cloned()
}

/// `steppedLive`: whose Live is `step` places from `current`, round the
/// end.
pub fn stepped(lives: &[Picture], current: Uuid, step: isize) -> Option<Uuid> {
    let n = lives.len() as isize;
    if n == 0 {
        return None;
    }
    let at = lives
        .iter()
        .position(|p| p.id.user == current)
        .map_or(0, |i| i as isize);
    Some(lives[(at + step).rem_euclid(n) as usize].id.user)
}

/// How long after a Live left the view its end still counts as the
/// view's (web `END_GRACE_MS`): the call can say that it stopped playing
/// before it says that it ended.
const END_GRACE: f64 = 1.0;

#[derive(Clone, Default)]
struct Float {
    /// Whose Live the viewer hid the view on.
    hidden: Option<Uuid>,
    /// The Live the viewer stepped to in the view.
    chosen: Option<Uuid>,
    /// How far the view is dragged from its corner, while it is.
    drag: Option<Vec2>,
    /// The place and size menu is open.
    menu: bool,
    /// The keyboard focus was in the view when it last showed.
    focus: bool,
    /// Whose Live the view showed last pass.
    shown: Option<Shown>,
    /// A Live that left the view and may have ended, since when.
    left: Option<(Shown, f64)>,
    /// Where the view was drawn last pass, in which corner and size.
    last: Option<(Rect, Corner, Size)>,
    /// A move to another corner or size: from where, since when.
    glide: Option<(Rect, f64)>,
    /// When the view came in.
    came: Option<f64>,
    /// When "Ausblenden" was pressed, and on whose Live: the view plays
    /// its way out, then goes.
    leaving: Option<(Uuid, f64)>,
    /// Where the view went, for a screen reader.
    said: Option<String>,
}

/// A Live in the view: in which call, whose, and their name.
#[derive(Clone, PartialEq)]
struct Shown {
    channel: Uuid,
    owner: Uuid,
    name: String,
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

/// No call: the next one starts with nothing hidden or chosen.
fn forget(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Float>(id()));
}

/// Whose Live the viewer hid the view on, while the view is on at all:
/// what "Bild einblenden" brings back.
pub fn hidden(ctx: &egui::Context) -> Option<Uuid> {
    load(ctx).hidden.filter(|_| prefs::get(ctx).live_float)
}

/// "Bild einblenden".
pub fn show_again(ctx: &egui::Context) {
    let mut float = load(ctx);
    float.hidden = None;
    store(ctx, float);
}

/// What a conversation's page tells the view each pass.
#[derive(Clone, Copy)]
struct PageFloor {
    /// The top of the typing line, which the toasts' room lies under.
    typing_top: f32,
    /// The composer's field, where the focus goes when the view goes.
    composer: Option<Id>,
    pass: u64,
}

fn floor_id() -> Id {
    Id::unique("gelabber-voice-floating-floor")
}

/// A conversation's page, each pass: the room ends above its typing line,
/// and the composer's field takes the focus the view had.
pub fn set_floor(ctx: &egui::Context, typing_top: f32, composer: Option<Id>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        d.insert_temp(
            floor_id(),
            PageFloor {
                typing_top,
                composer,
                pass,
            },
        );
    });
}

fn page_floor(ctx: &egui::Context) -> Option<PageFloor> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<PageFloor>(floor_id()))
        .filter(|f| f.pass == pass)
}

fn shown_id() -> Id {
    Id::unique("gelabber-voice-floating-shown")
}

/// "Zur neuesten Nachricht" centres in the part of `rect` beside a view in
/// a bottom corner (`--lr-live-float-shift`): the view as it was drawn
/// last pass, after the page.
pub fn beside(ctx: &egui::Context, rect: Rect) -> Rect {
    let pass = ctx.cumulative_pass_nr();
    let shown: Option<(Rect, Corner, u64)> = ctx.data(|d| d.get_temp(shown_id()));
    let Some((view, at, _)) = shown.filter(|(_, at, p)| !at.top() && *p + 1 >= pass) else {
        return rect;
    };
    if view.right() <= rect.left() || view.left() >= rect.right() {
        return rect;
    }
    if at.left() {
        Rect::from_min_max(pos2(view.right(), rect.top()), rect.max)
    } else {
        Rect::from_min_max(rect.min, pos2(view.left(), rect.bottom()))
    }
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
pub(crate) fn on_call_page(route: &Route, channel: Uuid) -> bool {
    matches!(route, Route::Channel(_, shown) | Route::Dm(shown) if *shown == channel)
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
    let now = ctx.input(|i| i.time);
    let all = lives(room);
    let mut float = load(&ctx);
    let settings = prefs::get(&ctx);
    let reduced = settings.motion.reduced(&ctx);
    // "Ausblenden" played its way out: the picture goes for that Live.
    if let Some((owner, at)) = float.leaving
        && (reduced || now - at >= f64::from(motion::EXIT))
    {
        float.hidden = Some(owner);
        float.leaving = None;
    }
    // "Ausblenden" lasts until that Live ends; a step in the view until
    // the chosen Live ends.
    let plays = |owner: Uuid| all.iter().any(|p| p.id.user == owner);
    if float.hidden.is_some_and(|owner| !plays(owner)) {
        float.hidden = None;
    }
    if float.chosen.is_some_and(|owner| !plays(owner)) {
        float.chosen = None;
    }
    let shown: Vec<Picture> = all
        .iter()
        .filter(|p| !p.key.is_some_and(|k| window::is_open(&ctx, k)))
        .cloned()
        .collect();
    let pic = live_of(&shown, pinned, float.chosen)
        .filter(|_| !on_call_page && settings.live_float && float.hidden.is_none());
    let current = pic.as_ref().map(|p| Shown {
        channel: room.channel,
        owner: p.id.user,
        name: room
            .person(p.id.user)
            .map_or_else(|| texts::people_member().to_owned(), |p| p.name.clone()),
    });
    end_notice(app, room, &all, &mut float, current.as_ref(), now);
    float.shown = current;
    let Some(pic) = pic else {
        gone(&ctx, &mut float);
        store(&ctx, float);
        video::unprefer(&ctx, app.call);
        return;
    };
    let name = float
        .shown
        .as_ref()
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let at = Corner::parse(&settings.live_float_corner);
    let size = Size::parse(&settings.live_float_size);
    let bounds = clear_of(
        under_message_toasts(
            room_rect(page, floor(&ctx, page)),
            at,
            crate::screens::shell::overlays::message_toasts::bottom(&ctx),
        ),
        at,
        claimed(&ctx, "chat-preview"),
        claimed(&ctx, "save-bar"),
    );
    let target = place(bounds, at, size, ctx.content_rect().width());
    // A new corner or size glides there from where the view was drawn
    // (where a drag let go), the way the web's `useGlide` does.
    if let Some((was, was_at, was_size)) = float.last
        && (was_at != at || was_size != size)
    {
        float.glide = (!reduced).then_some((was, now));
    }
    if float.last.is_none() {
        float.came = (!reduced).then_some(now);
    }
    let progress = |since: Option<f64>, length: f32| {
        since.map_or(1.0, |at| ((now - at) as f32 / length).clamp(0.0, 1.0))
    };
    let glided = progress(float.glide.map(|g| g.1), motion::STANDARD);
    let came = progress(float.came, motion::STANDARD);
    let leaving = float
        .leaving
        .map_or(0.0, |(_, at)| progress(Some(at), motion::EXIT));
    if glided >= 1.0 {
        float.glide = None;
    }
    if came >= 1.0 {
        float.came = None;
    }
    let mut rect = match float.glide {
        Some((from, _)) => lerp_rect(from, target, ease_out(glided)),
        None => target,
    }
    .translate(float.drag.unwrap_or_default());
    float.last = Some((rect, at, size));
    // It comes in rising and leaves sinking, as the toasts do.
    let opacity = ease_out(came) * (1.0 - leaving);
    rect = rect.translate(vec2(0.0, 8.0 * (1.0 - ease_out(came)) + 8.0 * leaving));
    if float.glide.is_some() || float.came.is_some() || float.leaving.is_some() {
        ctx.request_repaint();
    }
    let index = shown.iter().position(|p| p.id == pic.id).unwrap_or(0);
    let total = shown.len();
    let mut back = false;
    let mut hide = false;
    let mut corner_to = None;
    let mut size_to = None;
    let mut step = 0;
    let said = float.said.clone();
    // Over the page and the call bar's level, under popovers, dialogs and
    // toasts (all in the foreground).
    egui::Area::new(id())
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(&ctx, |ui| {
            ui.multiply_opacity(opacity);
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
                egui::WidgetInfo::labeled(egui::Role::Region, true, texts::float_label(&name))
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
                corner_to = Some(nearest(rect.center(), bounds));
                float.drag = None;
            }
            // Where the view went, said once it moved or took another size.
            if let Some(said) = &said {
                let node = Rect::from_min_size(bar.min, Vec2::splat(1.0));
                let response = ui.interact(node, id().with("said"), Sense::hover());
                crate::widgets::announce(&response, egui::Role::Status, said);
            }
            let button =
                |x: f32| Rect::from_center_size(pos2(x, bar.center().y), Vec2::splat(control::XS));
            // "Zurück zu Sofa": an arrow, not the speaker, which above a
            // picture reads as a sound control.
            let back_at = button(bar.left() + control::XS / 2.0);
            let back_label = if room.channel_name.is_empty() {
                texts::float_back_call().to_owned()
            } else {
                texts::float_back(&room.channel_name)
            };
            back = ui
                .put(
                    back_at,
                    IconButton::new(Icon::ArrowRight, &back_label)
                        .size(control::XS)
                        .icon_size(15.0)
                        .turned(2),
                )
                .clicked();
            let hide_at = button(bar.right() - control::XS / 2.0);
            let place_at = hide_at.translate(vec2(-(control::XS + 2.0), 0.0));
            // "Ausblenden": the picture, not the watch; its tooltip says so.
            if ui
                .put(
                    hide_at,
                    IconButton::new(Icon::Minimize, texts::float_hide())
                        .title(texts::float_hide_title())
                        .size(control::XS)
                        .icon_size(15.0),
                )
                .clicked()
            {
                hide = true;
            }
            let place_button = ui.put(
                place_at,
                IconButton::new(Icon::Move, texts::float_place())
                    .size(control::XS)
                    .icon_size(15.0),
            );
            if place_button.clicked() {
                float.menu = !float.menu;
            }
            if float.menu {
                let (picked, open) = place_menu(ui, place_at, at, size);
                float.menu = open;
                corner_to = corner_to.or(picked.0);
                size_to = picked.1;
            }
            // With several Lives: which one, and the way to the others.
            let stepper = (total > 1).then(|| {
                let words =
                    Block::single(ui, &format!("{}/{}", index + 1, total), text::META, c.muted);
                (words, control::XS * 2.0 + STEP_GAP * 2.0)
            });
            let stepper_w = stepper.as_ref().map_or(0.0, |(words, w)| words.width() + w);
            // Whose Live it is, the bar's strongest words (`.live-float-who`):
            // the Live tag, then the name, cut where the room ends.
            let tag = Block::single(
                ui,
                &texts::live_badge().to_uppercase(),
                TextStyle::new(10.0, 700.0, 1.3).tracking(0.04),
                c.on_live,
            );
            let tag_rect = Rect::from_min_size(
                pos2(back_at.right() + 4.0, bar.center().y - 9.0),
                vec2(tag.width() + 12.0, 18.0),
            );
            painter.rect_filled(tag_rect, corner(9.0), c.live);
            common::paint_mid(&painter, &tag, tag_rect.left() + 6.0, tag_rect.center().y);
            let name_left = tag_rect.right() + 6.0;
            let room_for_name = place_at.left() - GRIP_MIN - stepper_w - name_left;
            let words = common::line(
                ui,
                &name,
                text::UI.weight(600.0),
                c.text,
                room_for_name.max(1.0),
            );
            let name_w = if room_for_name > 0.0 {
                common::paint_mid(&painter, &words, name_left, bar.center().y);
                words.width()
            } else {
                0.0
            };
            let mut x = name_left + name_w;
            if let Some((words, _)) = stepper {
                let gap = STEP_GAP;
                let group = Rect::from_min_size(pos2(x, bar.top()), vec2(stepper_w, BAR));
                x += control::XS / 2.0;
                ui.interact(group, id().with("stepper"), Sense::hover())
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Group,
                            true,
                            texts::float_position(index + 1, total),
                        )
                    });
                if ui
                    .put(
                        button(x),
                        IconButton::new(Icon::Chevron, texts::float_previous())
                            .size(control::XS)
                            .icon_size(15.0)
                            .turned(1),
                    )
                    .clicked()
                {
                    step = -1;
                }
                x += control::XS / 2.0 + gap;
                common::paint_mid(&painter, &words, x, bar.center().y);
                x += words.width() + gap + control::XS / 2.0;
                if ui
                    .put(
                        button(x),
                        IconButton::new(Icon::Chevron, texts::float_next())
                            .size(control::XS)
                            .icon_size(15.0)
                            .turned(3),
                    )
                    .clicked()
                {
                    step = 1;
                }
                x += control::XS / 2.0;
            }
            // The free space is the handle: a quiet mark of two rows of
            // three dots says so (`.live-float-grip`).
            let free = Rect::from_min_max(pos2(x, bar.top()), pos2(place_at.left(), bar.bottom()));
            if free.width() >= GRIP_MIN {
                grip(&painter, free.center(), c.muted.gamma_multiply(0.7));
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
            // A press on the picture goes back to the call.
            back |= out.select;
            if let Some(on) = out.watch {
                app.call.watch(pic.id.user, on);
            }
            if let Some(mode) = out.view_mode {
                app.call.set_view_mode(pic.id.user, mode);
            }
        });
    // Whether the keyboard focus is in the view, for when it goes.
    float.focus = ctx
        .memory(|m| m.focused())
        .and_then(|focused| ctx.read_response(focused))
        .is_some_and(|r| rect.contains_rect(r.rect));
    if step != 0 {
        float.chosen = stepped(&shown, pic.id.user, step);
    }
    if hide && float.leaving.is_none() {
        if reduced {
            float.hidden = Some(pic.id.user);
        } else {
            float.leaving = Some((pic.id.user, now));
            ctx.request_repaint();
        }
    }
    let corner_to = corner_to.filter(|next| *next != at);
    let size_to = size_to.filter(|next| *next != size);
    if let Some(next) = corner_to {
        float.said = Some(texts::float_moved(next.label()));
    } else if let Some(next) = size_to {
        float.said = Some(texts::float_resized(next.label()));
    }
    if float.hidden.is_some() || back {
        gone(&ctx, &mut float);
    }
    store(&ctx, float);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(shown_id(), (rect, at, pass)));
    if let Some(next) = corner_to {
        prefs::update(&ctx, |p| p.live_float_corner = next.key().into());
    }
    if let Some(next) = size_to {
        prefs::update(&ctx, |p| p.live_float_size = next.key().into());
    }
    if back {
        app.nav
            .navigate_route(&Route::of_call(room.server, room.channel));
    }
}

/// The free space a grip mark needs beside the name (`.live-float-grip`).
const GRIP_MIN: f32 = 16.0;

/// Two rows of three dots around `center`, 4px apart.
fn grip(painter: &egui::Painter, center: Pos2, color: egui::Color32) {
    for dx in [-4.0, 0.0, 4.0] {
        for dy in [-2.0, 2.0] {
            painter.circle_filled(center + vec2(dx, dy), 1.0, color);
        }
    }
}

/// `--lr-ease`: quick at first, settling at the end.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn lerp_rect(from: Rect, to: Rect, t: f32) -> Rect {
    Rect::from_min_max(from.min.lerp(to.min, t), from.max.lerp(to.max, t))
}

/// A Live that ends while the view shows it does not just vanish: a quiet
/// toast says so (web `useEndNotice`). Not when the viewer hid it, went
/// back to the call or left it, nor when it stopped playing here and still
/// runs.
fn end_notice(
    app: &mut AppCtx,
    room: &Room,
    plays: &[Picture],
    float: &mut Float,
    now_shown: Option<&Shown>,
    now: f64,
) {
    if let Some(was) = float.shown.take()
        && now_shown.is_none_or(|s| s.owner != was.owner)
        && was.channel == room.channel
        && !plays.iter().any(|p| p.id.user == was.owner)
    {
        float.left = Some((was, now));
    }
    let Some((left, at)) = float.left.take() else {
        return;
    };
    if left.channel != room.channel
        || now_shown.is_some_and(|s| s.owner == left.owner)
        || now - at > END_GRACE
    {
        return;
    }
    if room.shares.iter().any(|p| p.id.user == left.owner) {
        float.left = Some((left, at));
        return;
    }
    app.toasts.notify(texts::float_ended(&left.name));
}

/// The view goes (hidden, back to the call, its Live ended): a focus that
/// was in it goes to the page's composer, as the web's goes to the page,
/// and the view takes no space beside "Zur neuesten Nachricht".
fn gone(ctx: &egui::Context, float: &mut Float) {
    float.menu = false;
    float.drag = None;
    float.last = None;
    float.glide = None;
    float.came = None;
    float.leaving = None;
    float.said = None;
    ctx.data_mut(|d| d.remove::<(Rect, Corner, u64)>(shown_id()));
    if !std::mem::take(&mut float.focus) {
        return;
    }
    match page_floor(ctx).and_then(|f| f.composer) {
        Some(composer) => ctx.memory_mut(|m| m.request_focus(composer)),
        None => {
            if let Some(focused) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
        }
    }
}

/// The corner and the size, chosen from a menu under the button
/// (`PlaceMenu`): the button stays under the pointer whatever is picked.
/// Returns the choice and whether the menu stays open.
fn place_menu(
    ui: &mut Ui,
    anchor: Rect,
    at: Corner,
    size: Size,
) -> ((Option<Corner>, Option<Size>), bool) {
    let ctx = ui.ctx().clone();
    const WIDTH: f32 = 200.0;
    let shown = Popover::new("voice-floating-place", anchor)
        .align_end()
        .min_width(WIDTH)
        .show(&ctx, |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            let width = WIDTH - 18.0;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut picked = (None, None);
            let row = |ui: &mut Ui, first: bool, label: &str, checked: bool| {
                // `.voice-menu-item`: 36 high, a 17px check, a 10px gap.
                let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::MenuItemRadio, true, checked, label)
                });
                if first {
                    crate::widgets::popover::focus_first(&response);
                }
                if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, corner(theme.radius.sm), c.hover);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                common::focus_visible(ui, &response, rect, theme.radius.sm);
                if checked {
                    icons::paint(
                        ui.painter(),
                        Icon::Check,
                        pos2(rect.left() + 10.0, rect.center().y - 8.5),
                        17.0,
                        c.muted,
                    );
                }
                let block = Block::single(ui, label, text::UI, c.text);
                common::paint_mid(ui.painter(), &block, rect.left() + 37.0, rect.center().y);
                ui.add_space(2.0);
                response.clicked()
            };
            for (i, corner) in Corner::ALL.into_iter().enumerate() {
                if row(ui, i == 0, corner.label(), corner == at) {
                    picked.0 = Some(corner);
                }
            }
            // `.voice-menu-separator`.
            let (line, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
            crate::widgets::rule_h(ui.painter(), c.border, line.x_range(), line.center().y);
            for s in Size::ALL {
                if row(ui, false, s.label(), s == size) {
                    picked.1 = Some(s);
                }
            }
            picked
        });
    match shown {
        Some(picked) => {
            let open = picked.0.is_none() && picked.1.is_none();
            (picked, open)
        }
        None => ((None, None), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Rect {
        // Beside a 288px sidebar, above a 56px call bar.
        Rect::from_min_max(pos2(288.0, 0.0), pos2(1280.0, 744.0))
    }

    /// New messages' toasts push a view in a top corner down, never one in
    /// a bottom corner, and never out of its room.
    #[test]
    fn message_toasts_move_only_a_view_in_a_top_corner() {
        let room = room_rect(page(), 680.0);
        for corner in Corner::ALL {
            let moved = under_message_toasts(room, corner, Some(160.0));
            if corner.top() {
                assert_eq!(moved.top(), 172.0, "{corner:?}");
            } else {
                assert_eq!(moved, room, "{corner:?}");
            }
            assert_eq!(under_message_toasts(room, corner, None), room);
            let full = under_message_toasts(room, corner, Some(900.0));
            assert!(room.contains_rect(full), "{corner:?}: {full:?}");
        }
    }

    /// A voice channel's new message card moves only a view in the top
    /// right down; the save bar moves a view in a bottom corner up, stuck
    /// or higher up under a short form (GEL-513).
    #[test]
    fn the_view_keeps_clear_of_the_chat_card_and_the_save_bar() {
        let page = page();
        let room = room_rect(page, page.bottom());
        let card = Rect::from_min_size(pos2(300.0, 64.0), vec2(320.0, 72.0));
        for corner in Corner::ALL {
            let moved = clear_of(room, corner, Some(card), None);
            if corner == Corner::TopRight {
                assert_eq!(moved.top(), 136.0 + 12.0);
            } else {
                assert_eq!(moved, room, "{corner:?}");
            }
        }
        let stuck = Rect::from_min_size(pos2(300.0, 744.0 - 12.0 - 58.0), vec2(600.0, 58.0));
        let high = Rect::from_min_size(pos2(300.0, 300.0), vec2(600.0, 58.0));
        for corner in Corner::ALL {
            let above = clear_of(room, corner, None, Some(stuck));
            let short = clear_of(room, corner, None, Some(high));
            if corner.top() {
                assert_eq!(above, room, "{corner:?}");
                assert_eq!(short, room, "{corner:?}");
            } else {
                assert_eq!(above.bottom(), stuck.top() - 12.0, "{corner:?}");
                assert_eq!(short.bottom(), high.top() - 12.0, "{corner:?}");
            }
        }
    }

    /// The view lies inside its room in every corner and size, and the
    /// room ends above its floor: a draft that grows pushes the view up or
    /// makes it smaller, it never ends up under it.
    #[test]
    fn the_view_stays_in_its_room_above_the_floor() {
        for floor in [680.0, 420.0, 180.0, 80.0] {
            let room = room_rect(page(), floor);
            assert!(room.bottom() <= floor - 12.0 || room.height() == 0.0);
            assert_eq!(room.top(), 52.0 + 12.0);
            for corner in Corner::ALL {
                for size in Size::ALL {
                    let view = place(room, corner, size, 1280.0);
                    assert!(
                        room.contains_rect(view),
                        "{corner:?} {size:?} above {floor}: {view:?} in {room:?}"
                    );
                }
            }
        }
        // Room enough: 360 wide, the bar and a 16:9 picture.
        let room = room_rect(page(), 680.0);
        let view = place(room, Corner::BottomRight, Size::Small, 1280.0);
        assert_eq!(view.size(), vec2(360.0, 8.0 + 32.0 + 3.0 + 198.0));
        assert_eq!(view.right_bottom(), pos2(1280.0 - 16.0, 680.0 - 12.0));
        // Large: half the window, up to 640, the room's width at most.
        let large = place(room, Corner::BottomRight, Size::Large, 1280.0);
        assert_eq!(large.width(), 640.0);
        assert_eq!(
            place(room, Corner::TopLeft, Size::Large, 1000.0).width(),
            500.0
        );
        let narrow = Rect::from_min_max(pos2(288.0, 0.0), pos2(800.0, 744.0));
        let room = room_rect(narrow, 680.0);
        assert_eq!(
            place(room, Corner::TopLeft, Size::Large, 1280.0).width(),
            480.0
        );
        // A narrow window: a phone's size.
        assert_eq!(
            place(room, Corner::TopLeft, Size::Small, 500.0).width(),
            240.0
        );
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

    /// Top right and small until chosen otherwise; what the device
    /// settings keep reads back.
    #[test]
    fn the_settings_read_back_and_start_top_right_and_small() {
        for corner in Corner::ALL {
            assert_eq!(Corner::parse(corner.key()), corner);
        }
        for size in Size::ALL {
            assert_eq!(Size::parse(size.key()), size);
        }
        assert_eq!(Corner::parse("somewhere"), Corner::TopRight);
        assert_eq!(Size::parse("huge"), Size::Small);
        let defaults = prefs::Prefs::default();
        assert_eq!(Corner::parse(&defaults.live_float_corner), Corner::TopRight);
        assert_eq!(Size::parse(&defaults.live_float_size), Size::Small);
    }
}
