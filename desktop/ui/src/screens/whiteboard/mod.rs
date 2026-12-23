//! The server's whiteboard, `/s/{id}/whiteboard` (web/src/whiteboard,
//! GEL-284, docs/native/ui-whiteboard.md): the header, and under it the
//! board with its tools.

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

use egui::{Id, Rect, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    BOARD_REACH, BoardColor, BoardElement, BoardShape, BoardSize, Client, Permission,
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
use crate::text::{Block, TextStyle};
use crate::theme::Theme;
use crate::timeout;
use crate::widgets::{Button, IconButton, load_error, rule_h};

const TITLE: TextStyle = TextStyle::new(15.0, 650.0, 1.5).tracking(-0.1 / 15.0);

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
    /// Why they cannot draw.
    held: Option<String>,
}

impl Rights {
    fn may_change(&self, element: &BoardElement) -> bool {
        self.held.is_none() && element.author_id == self.me
    }
}

/// Whether `server` has a whiteboard: not one of v0.31 (remove in v0.33).
pub fn offered(app: &AppCtx, server: Uuid) -> bool {
    app.client
        .with_state(|s| s.detail(server).is_some_and(|d| d.server.whiteboard))
}

pub fn open(app: &mut AppCtx, server: Uuid) {
    app.nav.navigate_route(&Route::Whiteboard(server));
}

/// The board the route shows, on every frame: opened, and closed with what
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

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid) {
    let theme = Theme::of(ui.ctx());
    crate::gradient::paint_page(ui.painter(), rect);
    let Some(rights) = rights(ui.ctx(), app, server) else {
        overview::load_error(ui, app, rect, server);
        return;
    };
    if !offered(app, server) {
        app.nav.replace(&Route::Server(server).path());
        return;
    }
    let (loaded, failed) = app.client.with_state(|s| {
        let board = s.whiteboard(server);
        board.map_or((false, false), |b| (b.loaded(), b.failed()))
    });
    header(
        ui,
        app,
        &theme,
        rect,
        server,
        rights.manages.then_some(loaded),
    );
    let area = Rect::from_min_max(pos2(rect.left(), rect.top() + HEADER_HEIGHT), rect.max);
    if loaded {
        let page = ui.ctx().data_mut(|d| {
            let new = || Arc::new(Mutex::new(Page::new(server)));
            d.get_temp_mut_or_insert_with(page_id(), new).clone()
        });
        surface::show(ui, app, &theme, area, &rights, &mut page.lock());
    } else if failed {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area.shrink(24.0)));
        if load_error(&mut ui, texts::load_failed(), false) {
            app.client.retry_whiteboard(server);
        }
    }
}

/// `None` until the server is loaded.
fn rights(ctx: &egui::Context, app: &AppCtx, server: Uuid) -> Option<Rights> {
    let now = app.client.http().server_now();
    app.client.with_state(|s| {
        let view = &s.detail(server)?.server;
        let hold = timeout::hold(ctx, view, now).map(|hold| timeout::sentence(hold, now));
        let mute = !view.can(Permission::SendMessages);
        let preview = s.previewing(server);
        let held = hold
            .or_else(|| mute.then(|| texts::read_only().to_owned()))
            .or_else(|| preview.then(|| gelabber_i18n::chat::composer_preview().to_owned()));
        Some(Rights {
            me: s.me()?.id,
            manages: view.can(Permission::ManageServer) && !preview,
            held,
        })
    })
}

/// `clear`: "Leeren" for who may, and whether it can be pressed yet.
fn header(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    page: Rect,
    server: Uuid,
    clear: Option<bool>,
) {
    let c = theme.c;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), HEADER_HEIGHT));
    let painter = ui.painter_at(rect);
    rule_h(&painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    let mid = rect.top() + (HEADER_HEIGHT - 1.0) / 2.0;
    let x = rect.left() + layout::HEADER_LEAD + 20.0;
    icons::paint(
        &painter,
        Icon::Whiteboard,
        pos2(x, mid - 9.0),
        18.0,
        c.muted,
    );
    let title = Block::single(ui, texts::title(), TITLE, c.text);
    common::paint_mid(&painter, &title, x + 28.0, mid);

    let close = Rect::from_center_size(pos2(rect.right() - 30.0, mid), Vec2::splat(36.0));
    if let Some(loaded) = clear {
        let button = || Button::new(texts::clear()).small().icon(Icon::Trash);
        let size = vec2(button().natural_width(ui), 32.0);
        let at = pos2(close.left() - 10.0 - size.x, mid - 16.0);
        let running = app.client.with_state(|s| {
            let op = s.op(&clear_whiteboard_op(server));
            matches!(op, Some(gelabber_client::OpState::Pending))
        });
        let button = button().disabled(!loaded || running);
        if ui.put(Rect::from_min_size(at, size), button).clicked() {
            let question = Question::danger(
                texts::clear_title(),
                Some(texts::clear_message()),
                texts::clear(),
                ConfirmAction::ClearWhiteboard { server },
            );
            overlays::ask(ui.ctx(), question);
        }
    }
    let button = IconButton::new(Icon::Close, texts::close())
        .icon_size(18.0)
        .at(close);
    if ui.add(button).clicked() {
        // To the voice channel it was opened from, else the overview.
        if app.nav.came_from().and_then(Route::server) == Some(server) {
            app.nav.back();
        } else {
            app.nav.navigate_route(&Route::Server(server));
        }
    }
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
        let server = self.server;
        let undoing = client.with_state(|s| {
            let board = s.whiteboard(server);
            self.history
                .undo(|id| board.is_some_and(|b| b.get(id).is_some()))
        });
        for step in undoing {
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
        client.with_state(|s| s.whiteboard(self.server)?.get(id).cloned())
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
