//! The server's whiteboard (GEL-284, docs/native/ui-whiteboard.md): in a
//! call on the server a picture on its stage, to draw on at the wall and
//! small beside it; outside a page, `/s/{id}/whiteboard`.

mod bars;
mod cursors;
mod history;
mod notes;
mod scene;
mod shapes;
mod surface;
#[cfg(test)]
mod tests;
mod view;

use std::sync::Arc;

use egui::{Id, Rect, Role, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    BOARD_REACH, BoardColor, BoardElement, BoardShape, BoardSize, Client, Hold, Permission,
    clear_whiteboard_op,
};
use gelabber_i18n::whiteboard as texts;
use parking_lot::Mutex;
use uuid::Uuid;

use self::history::{History, Step, Undoing};
use self::notes::Writing;
use self::scene::Scene;
use self::view::View;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::route::Route;
use crate::screens::layout::{self, HEADER_HEIGHT};
use crate::screens::shell::overlays::{self, ConfirmAction, Question};
use crate::screens::shell::{common, overview};
use crate::screens::voice::{session, stage};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::timeout;
use crate::widgets::{IconButton, Popover, load_error, popover, rule_h};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Move,
    Pen,
    Note,
    Rect,
    Arrow,
    Eraser,
}

impl Tool {
    /// Whether it puts something new on the board.
    fn draws(self) -> bool {
        !matches!(self, Self::Move | Self::Eraser)
    }

    fn strokes(self) -> bool {
        matches!(self, Self::Pen | Self::Rect | Self::Arrow)
    }
}

/// Where the keyboard goes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Note(Uuid),
    NoteTool,
}

/// An own note on its way to a new place.
#[derive(Clone, Copy, Debug)]
struct Shift {
    id: Uuid,
    by: Vec2,
    /// With the arrow keys: it stays there once they are let go.
    keys: bool,
}

/// The page while it shows; opened again, it starts anew.
struct Page {
    server: Uuid,
    /// `None` until the board is read.
    view: Option<View>,
    /// The size the view was last fitted to; `None` once someone moved or
    /// zoomed it, and it stays as they left it.
    fitted: Option<Vec2>,
    /// While the board is still coming and nobody laid a hand on it: the
    /// [`Scene::version`] the view was fitted to. It takes in the rest too.
    follows: Option<u64>,
    /// Since when more of the board is on its way.
    partial_since: Option<f64>,
    /// How much of the board's height is under the bars.
    covered: f32,
    tool: Tool,
    color: BoardColor,
    size: BoardSize,
    scene: Scene,
    history: History,
    /// [`gelabber_client::Whiteboard::cleared`] of the steps in `history`.
    cleared: u64,
    gesture: Option<surface::Gesture>,
    shift: Option<Shift>,
    writing: Option<Writing>,
    /// The own note pressed last, and when.
    tapped: Option<(Uuid, f64)>,
    focus: Option<Focus>,
    /// The note the keyboard was on in the last frame.
    at_note: Option<Uuid>,
    pointer: cursors::Own,
}

/// What the user may do on the board.
struct Rights {
    me: Uuid,
    /// Holds `manage_server`: erases what others drew, and clears.
    manages: bool,
    /// They cannot draw.
    held: bool,
    /// Why, where the page does not say it already.
    reason: Option<String>,
}

impl Rights {
    fn may_change(&self, element: &BoardElement) -> bool {
        !self.held && element.author_id == self.me
    }
}

/// The whiteboard of `server`: on the stage of a running call there, else on
/// its page.
pub fn open(ctx: &egui::Context, app: &mut AppCtx, server: Uuid) {
    match app.call.with_state(session::joined) {
        Some(call) if call.0 == server => {
            stage::show_board(ctx, call, true);
            app.nav.navigate_route(&Route::of_call(call.0, call.1));
        }
        _ => app.nav.navigate_route(&Route::Whiteboard(server)),
    }
}

/// The whiteboard that `route` shows: its page, or the stage it hangs on.
pub fn shown_on(ctx: &egui::Context, app: &AppCtx, route: &Route) -> Option<Uuid> {
    match *route {
        Route::Whiteboard(server) => Some(server),
        Route::Channel(server, channel) => {
            let here = app.call.with_state(session::joined) == Some((server, channel));
            (here && stage::board_shown(ctx, (server, channel))).then_some(server)
        }
        _ => None,
    }
}

/// The board that shows, on every frame: opened, and closed with what
/// was still being written on it.
pub fn keep_open(ctx: &egui::Context, app: &AppCtx, board: Option<Uuid>) {
    let page = ctx.data(|d| d.get_temp::<Arc<Mutex<Page>>>(page_id()));
    if let Some(page) = page
        && Some(page.lock().server) != board
    {
        page.lock().end_writing(app.client, false);
        page.lock().end_shift(app.client);
        ctx.data_mut(|d| d.remove::<Arc<Mutex<Page>>>(page_id()));
    }
    app.client.show_whiteboard(board);
}

fn page_id() -> Id {
    Id::unique("gelabber-whiteboard-page")
}

/// What is on the board of `server`: read, or why not.
fn state(app: &AppCtx, server: Uuid) -> (bool, bool) {
    app.client.with_state(|s| {
        let board = s.whiteboard(server);
        board.map_or((false, false), |b| (b.loaded(), b.failed()))
    })
}

fn page(ctx: &egui::Context, server: Uuid) -> Arc<Mutex<Page>> {
    ctx.data_mut(|d| {
        let new = || Arc::new(Mutex::new(Page::new(server)));
        d.get_temp_mut_or_insert_with(page_id(), new).clone()
    })
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid) {
    let theme = Theme::of(ui.ctx());
    crate::gradient::paint_page(ui.painter(), rect);
    let Some(rights) = rights(ui.ctx(), app, server) else {
        overview::load_error(ui, app, rect, server);
        return;
    };
    if header(ui, app, &theme, rect, server, rights.manages) {
        // To where it was opened from, else the overview.
        if app.nav.came_from().and_then(Route::server) == Some(server) {
            app.nav.back();
        } else {
            app.nav.navigate_route(&Route::Server(server));
        }
    }
    let area = Rect::from_min_max(pos2(rect.left(), rect.top() + HEADER_HEIGHT), rect.max);
    let area = crate::screens::shell::rules::row(ui, app, server, area);
    board(ui, app, &theme, area, server, &rights);
}

/// The board to draw on, in `area`.
fn board(ui: &mut Ui, app: &mut AppCtx, theme: &Theme, area: Rect, server: Uuid, rights: &Rights) {
    let (loaded, failed) = state(app, server);
    if loaded {
        let page = page(ui.ctx(), server);
        surface::show(ui, app, theme, area, rights, &mut page.lock());
    } else if failed {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area.shrink(24.0)));
        if load_error(&mut ui, texts::load_failed(), false) {
            app.client.retry_whiteboard(server);
        }
    }
}

/// What the board lies on where it hangs on the stage.
fn sheet(ui: &Ui, theme: &Theme, rect: Rect) {
    let border = Stroke::new(1.0, theme.c.border);
    let radius = corner(theme.radius.lg);
    let fill = theme.c.surface;
    ui.painter()
        .rect(rect, radius, fill, border, StrokeKind::Inside);
}

/// The board at the wall of the stage, to draw on; true once it was closed.
pub fn on_stage(ui: &mut Ui, app: &mut AppCtx, server: Uuid, rect: Rect) -> bool {
    let theme = Theme::of(ui.ctx());
    sheet(ui, &theme, rect);
    let Some(mut rights) = rights(ui.ctx(), app, server) else {
        return false;
    };
    // The page has a row for the rules still to accept, the stage has not.
    if rights.held && rights.reason.is_none() {
        let now = app.client.http().server_now();
        rights.reason = Some(timeout::sentence(Hold::Rules, now));
    }
    board(ui, app, &theme, rect.shrink(1.0), server, &rights);
    let mid = rect.top() + 8.0 + 16.0;
    let edge = rect.right() - 8.0;
    let width = 32.0 + if rights.manages { 36.0 } else { 0.0 };
    let bar = Rect::from_min_max(pos2(edge - width, mid - 16.0), pos2(edge, mid + 16.0));
    let radius = corner(theme.radius.sm);
    ui.painter().rect_filled(bar, radius, theme.c.surface);
    buttons(ui, app, server, edge, mid, rights.manages)
}

/// The board as a small picture beside the wall; true once pressed.
pub fn small(ui: &mut Ui, app: &AppCtx, server: Uuid, rect: Rect) -> bool {
    let theme = Theme::of(ui.ctx());
    picture(ui, app, server, rect);
    let id = Id::unique("gelabber-whiteboard-small");
    let response = common::click(ui, rect, id);
    crate::widgets::announce(&response, Role::Button, texts::title());
    let name = Block::single(ui, texts::title(), text::META.weight(600.0), theme.c.text);
    let size = name.size() + vec2(12.0, 4.0);
    let pill = Rect::from_min_size(rect.left_bottom() + vec2(4.0, -4.0 - size.y), size);
    let radius = corner(theme.radius.sm);
    ui.painter().rect_filled(pill, radius, theme.c.elevated);
    name.paint(ui.painter(), pill.min + vec2(6.0, 2.0));
    common::focus_visible(ui, &response, rect, theme.radius.lg);
    response.clicked()
}

/// All of the board in `rect`, only to look at.
pub fn picture(ui: &mut Ui, app: &AppCtx, server: Uuid, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    sheet(ui, &theme, rect);
    if state(app, server).0 {
        let page = page(ui.ctx(), server);
        surface::picture(ui, app.client, &theme, rect.shrink(1.0), &mut page.lock());
    }
}

/// `None` until the server is loaded.
fn rights(ctx: &egui::Context, app: &AppCtx, server: Uuid) -> Option<Rights> {
    let now = app.client.http().server_now();
    app.client.with_state(|s| {
        let view = &s.detail(server)?.server;
        let hold = timeout::hold(ctx, view, now);
        let mute = !view.can(Permission::SendMessages);
        let preview = s.previewing(server);
        let reason = hold
            .filter(|hold| *hold != Hold::Rules)
            .map(|hold| timeout::sentence(hold, now))
            .or_else(|| mute.then(|| texts::read_only().to_owned()))
            .or_else(|| preview.then(|| gelabber_i18n::chat::composer_preview().to_owned()));
        Some(Rights {
            me: s.me()?.id,
            manages: view.can(Permission::ManageServer) && !preview,
            held: hold.is_some() || mute || preview,
            reason,
        })
    })
}

/// The page's header; true once the board was closed.
fn header(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    page: Rect,
    server: Uuid,
    clears: bool,
) -> bool {
    let c = theme.c;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), HEADER_HEIGHT));
    let painter = ui.painter_at(rect);
    rule_h(&painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    let mid = rect.top() + (HEADER_HEIGHT - 1.0) / 2.0;
    let x = rect.left() + layout::HEADER_LEAD + 20.0;
    let at = pos2(x, mid - icons::LG / 2.0);
    icons::paint(&painter, Icon::Whiteboard, at, icons::LG, c.muted);
    let title = Block::single(ui, texts::title(), text::BODY.weight(600.0), c.text);
    common::paint_mid(&painter, &title, x + 28.0, mid);
    buttons(ui, app, server, rect.right() - 12.0, mid, clears)
}

fn menu_id() -> Id {
    Id::unique("gelabber-whiteboard-menu")
}

/// "×", and before it "…" with "Leeren" for who may (`clears`), ending at
/// `right`; true once the board was closed.
fn buttons(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    right: f32,
    mid: f32,
    clears: bool,
) -> bool {
    let ctx = ui.ctx().clone();
    let at = |right: f32| Rect::from_min_size(pos2(right - 32.0, mid - 16.0), Vec2::splat(32.0));
    if clears {
        let anchor = at(right - 36.0);
        let mut open = ctx.data(|d| d.get_temp::<bool>(menu_id())).unwrap_or(false);
        let more = IconButton::new(Icon::More, texts::more())
            .pressed(open)
            .at(anchor);
        if ui.add(more).clicked() {
            open = !open;
        }
        if open {
            let running = app.client.with_state(|s| {
                let op = s.op(&clear_whiteboard_op(server));
                matches!(op, Some(gelabber_client::OpState::Pending))
            });
            // Nobody empties a board they have not seen.
            let partial = |s: &gelabber_client::State| {
                s.whiteboard(server)
                    .is_some_and(gelabber_client::Whiteboard::partial)
            };
            let empty = running || !state(app, server).0 || app.client.with_state(partial);
            let pressed = Popover::new("whiteboard-menu", anchor)
                .align_end()
                .show(&ctx, |ui| {
                    ui.add_enabled_ui(!empty, |ui| {
                        popover::menu_item(ui, Some(Icon::Trash), texts::clear(), true).clicked()
                    })
                    .inner
                });
            open = pressed == Some(false);
            if pressed == Some(true) {
                let question = Question::danger(
                    texts::clear_title(),
                    Some(texts::clear_message()),
                    texts::clear(),
                    ConfirmAction::ClearWhiteboard { server },
                );
                overlays::ask(&ctx, question);
            }
        }
        ctx.data_mut(|d| d.insert_temp(menu_id(), open));
    }
    let close = IconButton::new(Icon::Close, texts::close()).at(at(right));
    ui.add(close).clicked()
}

/// A place as the server takes it.
fn on_board(at: egui::Pos2) -> [i32; 2] {
    [at.x, at.y].map(|v| (v.round() as i32).clamp(-BOARD_REACH, BOARD_REACH))
}

/// A note `by` further, as far as the board goes.
fn moved(note: &BoardShape, by: Vec2) -> BoardShape {
    let mut note = note.clone();
    if let BoardShape::Note { x, y, .. } = &mut note {
        [*x, *y] = on_board(pos2(*x as f32, *y as f32) + by);
    }
    note
}

impl Page {
    fn new(server: Uuid) -> Self {
        Self {
            server,
            view: None,
            fitted: None,
            follows: None,
            partial_since: None,
            covered: 0.0,
            // Looking at the board leaves nothing on it by accident.
            tool: Tool::Move,
            color: BoardColor::Text,
            size: BoardSize::M,
            scene: Scene::default(),
            history: History::default(),
            cleared: 0,
            gesture: None,
            shift: None,
            writing: None,
            tapped: None,
            focus: None,
            at_note: None,
            pointer: cursors::Own::default(),
        }
    }

    /// Takes over what changed on the board.
    fn follow(&mut self, ui: &Ui, client: &Client) {
        client.with_state(|s| {
            let Some(board) = s.whiteboard(self.server) else {
                return;
            };
            self.scene.follow(ui, board);
            if self.cleared != board.cleared() {
                self.cleared = board.cleared();
                self.history.clear();
            }
        });
    }

    /// Puts new elements on top, as one step.
    fn add(&mut self, client: &Client, shapes: Vec<BoardShape>) -> Vec<Uuid> {
        let put = |shape| {
            let id = Uuid::new_v4();
            client.put_on_whiteboard(self.server, id, shape, None);
            id
        };
        let ids: Vec<_> = shapes.into_iter().map(put).collect();
        self.history.push(Step::Added(ids.clone()));
        ids
    }

    fn change(&mut self, client: &Client, id: Uuid, shape: BoardShape) {
        let Some(before) = self.there(client, id) else {
            return;
        };
        if before.shape.as_ref() != Some(&shape) {
            client.change_on_whiteboard(self.server, id, shape);
            self.history.push(Step::Changed(before));
        }
    }

    /// Removes an element at once; [`Self::erased`] makes the step of it.
    fn erase(&self, client: &Client, id: Uuid) -> Option<Arc<BoardElement>> {
        let gone = self.there(client, id)?;
        client.take_off_whiteboard(self.server, id);
        Some(gone)
    }

    /// What one drag of the eraser removed. Only one's own can come back.
    fn erased(&mut self, me: Uuid, mut gone: Vec<Arc<BoardElement>>) {
        gone.retain(|element| element.author_id == me);
        if !gone.is_empty() {
            self.history.push(Step::Erased(gone));
        }
    }

    fn undo(&mut self, client: &Client) {
        let undoing = self.history.undo(|id| there(client, self.server, id));
        self.run(client, undoing);
    }

    fn redo(&mut self, client: &Client) {
        let doing = self.history.redo(|id| there(client, self.server, id));
        self.run(client, doing);
    }

    fn run(&self, client: &Client, steps: Vec<Undoing>) {
        let server = self.server;
        for step in steps {
            match step {
                Undoing::Remove(id) => client.take_off_whiteboard(server, id),
                Undoing::Put(id, shape, z) => {
                    client.put_on_whiteboard(server, id, shape, Some(z));
                }
                Undoing::Change(id, shape) => client.change_on_whiteboard(server, id, shape),
            }
        }
    }

    fn there(&self, client: &Client, id: Uuid) -> Option<Arc<BoardElement>> {
        there(client, self.server, id)
    }

    fn end_shift(&mut self, client: &Client) {
        let Some(shift) = self.shift.take() else {
            return;
        };
        let note = self.there(client, shift.id);
        if let Some(shape) = note.as_ref().and_then(|note| note.shape.as_ref()) {
            self.change(client, shift.id, moved(shape, shift.by));
        }
    }
}

/// The element `id` while it is on the board of `server`.
fn there(client: &Client, server: Uuid, id: Uuid) -> Option<Arc<BoardElement>> {
    client.with_state(|s| s.whiteboard(server)?.get(id).cloned())
}
