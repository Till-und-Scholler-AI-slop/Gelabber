//! "Entdecken" (pages/DiscoverPage.tsx, pages/discover.css; reference
//! docs/design/v0.10/directory.png): the servers their owners put in the
//! directory, a search kept in the address with a language and a topic
//! filter beside it, one row per server with its button and "…" menu, and the
//! request dialog; "Melden" opens the shell's report dialog. A server tag
//! (GEL-98) opens one of the rows as a card. Only while the
//! instance runs a directory (`GET /api/directory`).

mod dialogs;
pub mod own;
pub mod request_message;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_own;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{
    ApiError, DirectoryLanguage, DirectoryStatus, JoinMode, Listing, ListingPage, OpState,
    RequestState,
};
use gelabber_i18n::discovery as texts;
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::images::ImageState;
use crate::initials::{tile_initials, tile_tone};
use crate::route::{DiscoverSearch, Route};
use crate::screens::settings::controls;
use crate::screens::shell::row_menu::{self, Owner};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{
    Button, IconButton, Modal, ModalWidth, Tooltip, empty, menu, snap, tooltip::Side,
};

/// `SEARCH_DEBOUNCE_MS`: typing waits this long before the search moves.
const DEBOUNCE: f64 = 0.25;
/// `STALE_MS`: the status and the listings are read again after a minute.
const STALE: Duration = Duration::from_secs(60);

type Answer<T> = Pending<Result<T, ApiError>>;

/// `GET /api/directory` for the signed-in account.
#[derive(Default)]
struct StatusCache {
    value: Option<DirectoryStatus>,
    /// The last read failed: without an earlier answer the tile stays
    /// away (`retry: false`) until a read after a minute, the window's
    /// focus or a visit of /discover succeeds.
    failed: bool,
    read_at: Option<Instant>,
    request: Option<Answer<DirectoryStatus>>,
}

/// The rows of one search, 30 at a time.
#[derive(Default)]
struct List {
    /// The search being shown (`q`, `lang`, `topic`).
    key: Option<DiscoverSearch>,
    /// The search `rows` and `next` came from: until a new search has its
    /// own, the previous one's rows stay (`keepPreviousData`).
    rows_key: Option<DiscoverSearch>,
    rows: Option<Vec<Listing>>,
    next: Option<u32>,
    read_at: Option<Instant>,
    /// The search being read, with its offset (0: from the top).
    request: Option<(DiscoverSearch, u32, Answer<ListingPage>)>,
    /// The last read failed; `more` when it was a further page.
    failed: Option<bool>,
    /// Read again on the next frame (`jn`, a refused join).
    stale: bool,
}

#[derive(Default)]
struct State {
    account: Option<Uuid>,
    status: StatusCache,
    list: List,
    /// The search field, what it settled on, and when it last changed.
    input: String,
    typed: String,
    changed_at: f64,
    /// The `q` of the address last seen.
    seen: Option<String>,
    /// The pass the page was last drawn in: a new visit reads again.
    drawn: u64,
    /// The pass the route last checked the status in (`requireDirectory`).
    guarded: u64,
    /// "Beitreten" in flight (`join_listing:<id>` ops).
    joining: HashSet<Uuid>,
    withdrawing: Option<(Uuid, Answer<()>)>,
    request: Option<dialogs::RequestForm>,
    /// A request whose dialog closed while it was being sent.
    request_sent: Option<(Uuid, Answer<gelabber_client::RequestAnswer>)>,
    card: Option<Card>,
    own: own::Own,
    /// See [`requests_version`].
    requests_version: u64,
}

/// The one listing a server tag opened (GEL-98).
struct Card {
    server: Uuid,
    listing: Option<Listing>,
    request: Option<Answer<Listing>>,
    failed: Option<ApiError>,
    /// Read on the next frame.
    stale: bool,
}

impl State {
    /// What is shown is out of date: the rows, the card and the account's
    /// own requests read again.
    fn outdated(&mut self) {
        self.list.stale = true;
        self.own.stale = true;
        if let Some(card) = &mut self.card {
            card.stale = true;
        }
    }
}

fn shared(ctx: &egui::Context) -> Arc<Mutex<State>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(Id::unique("gelabber-discover"), || {
            Arc::new(Mutex::new(State::default()))
        })
        .clone()
    })
}

fn with<R>(ctx: &egui::Context, f: impl FnOnce(&mut State) -> R) -> R {
    let state = shared(ctx);
    let mut s = state.lock();
    f(&mut s)
}

fn account(app: &AppCtx) -> Option<Uuid> {
    app.client.with_state(|s| s.me().map(|m| m.id))
}

/// Everything of another account is dropped.
fn follow_account(s: &mut State, account: Option<Uuid>) {
    if s.account != account {
        *s = State {
            account,
            ..State::default()
        };
    }
}

// --------------------------------------------------------------- status

/// Reads the status when nothing is known for the account yet, or (`fresh`)
/// when the last read is older than a minute; takes a finished read.
fn poll_status(ctx: &egui::Context, app: &AppCtx, s: &mut State, fresh: bool) {
    let status = &mut s.status;
    if let Some(result) = poll(&mut status.request) {
        status.read_at = Some(Instant::now());
        match result {
            Ok(value) => {
                status.value = Some(value);
                status.failed = false;
            }
            Err(error) => {
                tracing::warn!("directory status: {error}");
                status.failed = true;
            }
        }
    }
    let unread = status.read_at.is_none();
    let old = fresh && status.read_at.is_some_and(|at| at.elapsed() >= STALE);
    if status.request.is_none() && (unread || old) {
        let http = app.client.http().clone();
        status.request = Some(Pending::spawn(app.client, async move {
            http.directory_status().await
        }));
        ctx.request_repaint();
    }
}

/// The last answer's `enabled`, kept through a failed refresh as the
/// web's query keeps its data; with no answer a failed read counts as off.
fn shown(status: &StatusCache) -> Option<bool> {
    match (&status.value, status.failed) {
        (Some(value), _) => Some(value.enabled),
        (None, true) => Some(false),
        (None, false) => None,
    }
}

/// Whether the instance runs a directory for the signed-in account:
/// `None` until the first answer (`useDirectoryStatus().data?.enabled`).
/// Once a minute old the status is read again when the window gets the
/// focus back (`refetchOnWindowFocus`), and after a failed read on any
/// frame, so
/// a blip or a directory turned on later does not hide the tile for good.
pub fn enabled(ctx: &egui::Context, app: &AppCtx) -> Option<bool> {
    let account = account(app)?;
    let focused = ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(true)))
    });
    with(ctx, |s| {
        follow_account(s, Some(account));
        // No timer of its own: an idle app stays idle, and the next frame
        // after the minute reads again.
        poll_status(ctx, app, s, focused || s.status.failed);
        shown(&s.status)
    })
}

/// What the instance answered, `None` until it did and after a failed read
/// with no answer (`useDirectoryStatus().data?.enabled`), unlike
/// [`enabled`]: the server settings show Verzeichnis switched off only on
/// an answer (GEL-219).
pub fn answered(ctx: &egui::Context, app: &AppCtx) -> Option<bool> {
    enabled(ctx, app)?;
    with(ctx, |s| s.status.value.as_ref().map(|v| v.enabled))
}

/// The /discover route's check (`requireDirectory`): as [`enabled`], but
/// on the way in a failed read with no answer is read again first, as
/// `ensureQueryData` fetches what it does not have.
pub fn guard(ctx: &egui::Context, app: &AppCtx) -> Option<bool> {
    account(app)?;
    with(ctx, |s| {
        let frame = ctx.cumulative_frame_nr();
        let visit = s.guarded + 1 < frame;
        s.guarded = frame;
        let status = &mut s.status;
        if visit && status.failed && status.value.is_none() && status.request.is_none() {
            status.failed = false;
            status.read_at = None;
        }
    });
    enabled(ctx, app)
}

/// A request of the account's was accepted (`jn`) or declined (`jd`), or
/// sent or withdrawn on the page of an invite link.
pub fn requests_changed(ctx: &egui::Context) {
    with(ctx, |s| {
        s.outdated();
        s.requests_version += 1;
    });
    ctx.request_repaint();
}

/// Moves whenever one of the account's requests to join did: what an invite
/// link shows of it (GEL-153) is read again then.
pub fn requests_version(ctx: &egui::Context) -> u64 {
    with(ctx, |s| s.requests_version)
}

/// A listing was saved in the server settings (`refreshDirectory`): the
/// rows and the status, with its counts, read again.
pub fn listing_saved(ctx: &egui::Context) {
    with(ctx, |s| {
        s.list.stale = true;
        s.status.read_at = None;
    });
    ctx.request_repaint();
}

// ----------------------------------------------------------------- page

/// The page's widest column, its insets included.
const MEASURE: f32 = 940.0;
/// Under this width the page's insets shrink.
const NARROW: f32 = 560.0;
/// Under this width a row's button stands under its text.
const STACKED: f32 = 520.0;
/// A row's picture, and in a narrow row.
const TILE: f32 = 72.0;
const TILE_SMALL: f32 = 48.0;
/// The search beside the filters is this wide.
const SEARCH_MIN: f32 = 180.0;
const SEARCH_MAX: f32 = 320.0;
/// The least room an empty page's sentence and buttons take.
const EMPTY_MIN: f32 = 140.0;

/// What a row's button offers (`listingAction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A member: "Öffnen".
    Open,
    /// An open server: "Beitreten".
    Join,
    /// "Beitritt anfragen".
    Request,
    /// Pending: "Angefragt", disabled.
    Requested,
    /// The cooldown: "Nicht angenommen", disabled.
    Declined,
}

pub fn action(listing: &Listing) -> Action {
    if listing.member {
        return Action::Open;
    }
    // An open server lets anyone in, also someone who asked while it was not.
    if listing.join_mode == JoinMode::Open {
        return Action::Join;
    }
    match listing.request {
        Some(RequestState::Pending) => Action::Requested,
        Some(RequestState::Declined) => Action::Declined,
        None => Action::Request,
    }
}

/// `validateQuery`: one line of at most [`DiscoverSearch::QUERY_MAX`] characters.
fn query_ok(raw: &str) -> bool {
    let value = raw.trim();
    value.chars().count() <= DiscoverSearch::QUERY_MAX && !value.chars().any(char::is_control)
}

/// Rewrites one server's row, on the page and on the card.
fn patch(s: &mut State, server: Uuid, update: impl Fn(&mut Listing)) {
    let card = s.card.iter_mut().flat_map(|card| &mut card.listing);
    for listing in s.list.rows.iter_mut().flatten().chain(card) {
        if listing.server_id == server {
            update(listing);
        }
    }
}

/// Reads `search` from `offset` (0: anew, keeping the old rows on screen
/// until the new ones arrive, as `keepPreviousData`).
fn read(app: &AppCtx, s: &mut State, search: &DiscoverSearch, offset: u32) {
    let http = app.client.http().clone();
    let DiscoverSearch { q, lang, topic } = search.clone();
    let pending = Pending::spawn(app.client, async move {
        http.listings(q.as_deref(), lang.as_deref(), topic.as_deref(), offset)
            .await
    });
    s.list.request = Some((search.clone(), offset, pending));
    s.list.stale = false;
}

/// The search field follows the address and the address the field
/// (`DiscoverPage`'s `seen`, `typed` and the effect after it).
fn follow_search(ui: &Ui, app: &mut AppCtx, s: &mut State, search: &DiscoverSearch) {
    let q = search.q.clone().unwrap_or_default();
    let now = ui.input(|i| i.time);
    if s.seen.as_deref() != Some(q.as_str()) {
        let first = s.seen.is_none();
        s.seen = Some(q.clone());
        // A search the page did not write (back, the rail's tile) replaces
        // the field.
        if first || (q != s.typed && q != s.input.trim()) {
            s.input = q.clone();
            s.typed = q.clone();
        }
    }
    let trimmed = s.input.trim().to_owned();
    if trimmed != s.typed {
        let left = DEBOUNCE - (now - s.changed_at);
        if left <= 0.0 {
            s.typed = trimmed.clone();
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(left.max(0.01)));
        }
    }
    if s.typed == trimmed && s.typed != q && query_ok(&s.typed) {
        let route = Route::Discover(DiscoverSearch::new(
            Some(&s.typed),
            search.lang.as_deref(),
            search.topic.as_deref(),
        ));
        app.nav.replace(&route.path());
    }
}

/// The page column (`DiscoverPage`): the search with its filters and the
/// rows; the dialogs over it.
pub fn page(ui: &mut Ui, app: &mut AppCtx, search: &DiscoverSearch) {
    let ctx = ui.ctx().clone();
    let state = shared(&ctx);
    let mut guard = state.lock();
    let s = &mut *guard;
    follow_account(s, account(app));
    let frame = ctx.cumulative_frame_nr();
    let visit = s.drawn + 1 < frame;
    s.drawn = frame;
    poll_status(&ctx, app, s, visit);
    if visit {
        s.seen = None;
        s.list.stale |= s.list.read_at.is_none_or(|at| at.elapsed() >= STALE);
    }
    follow_search(ui, app, s, search);
    take_rows(s, search);
    take_answers(app, s);
    // The rows wait for the status, as the route's `beforeLoad` does: off,
    // the page is not found and reads nothing.
    let on = s.status.value.as_ref().is_some_and(|v| v.enabled);
    let new_search = s.list.key.as_ref() != Some(search);
    if on && (new_search || (s.list.stale && s.list.request.is_none())) {
        if new_search {
            s.list.key = Some(search.clone());
            s.list.failed = None;
        }
        read(app, s, search, 0);
    }

    let languages = s
        .status
        .value
        .as_ref()
        .map(|v| v.languages.clone())
        .unwrap_or_default();
    let page = ui.max_rect();
    column(ui, "discover", texts::page_title(), |ui| {
        content(ui, app, s, &languages, search, page);
    });
    dialogs::show(&ctx, app, s);
}

/// The page's column (`.discover-page`) under its `title`.
fn column(ui: &mut Ui, id: &str, title: &str, add: impl FnOnce(&mut Ui)) {
    let rect = ui.max_rect();
    controls::titled(ui, rect, title);
    let body = below_header(rect);
    let inset = if rect.width() < NARROW {
        space::S4
    } else {
        space::S10
    };
    controls::scroll(ui, body, id, None, |ui| {
        let left = ui.cursor().min.x;
        let width = (ui.available_width().min(MEASURE) - 2.0 * inset).max(0.0);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(left + inset, ui.cursor().min.y + space::S4),
                    vec2(width, f32::INFINITY),
                ))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        add(&mut child);
        let used = child.min_rect();
        ui.advance_cursor_after_rect(Rect::from_min_max(
            pos2(left, body.top()),
            pos2(left + width + 2.0 * inset, used.bottom() + space::S10),
        ));
    });
}

fn below_header(page: Rect) -> Rect {
    Rect::from_min_max(pos2(page.left(), page.top() + 52.0), page.max)
}

/// The room an empty page's sentence has: the page under what is drawn.
fn rest(ui: &Ui, page: Rect) -> Rect {
    let top = ui.cursor().top();
    Rect::from_min_max(
        pos2(page.left(), top),
        pos2(page.right(), page.bottom().max(top + EMPTY_MIN)),
    )
}

/// The rows, once they are read.
fn take_rows(s: &mut State, search: &DiscoverSearch) {
    let done = s
        .list
        .request
        .as_mut()
        .and_then(|(key, offset, pending)| pending.take().map(|r| (key.clone(), *offset, r)));
    if let Some((key, offset, result)) = done {
        s.list.request = None;
        if &key == search {
            s.list.read_at = Some(Instant::now());
            match result {
                Ok(page) => {
                    s.list.failed = None;
                    s.list.next = page.next_offset;
                    match (&mut s.list.rows, offset) {
                        (Some(rows), o) if o > 0 => rows.extend(page.listings),
                        (rows, _) => *rows = Some(page.listings),
                    }
                    s.list.rows_key = Some(key);
                }
                Err(error) => {
                    tracing::warn!("directory listings: {error}");
                    s.list.failed = Some(offset > 0);
                    // Another search's rows are not this one's: the error
                    // takes their place.
                    if s.list.rows_key.as_ref() != Some(&key) {
                        s.list.rows = None;
                        s.list.next = None;
                        s.list.rows_key = None;
                    }
                }
            }
        }
    }
}

/// What finished since the last frame of what a row's button and menu
/// started: a join, a withdrawal, a request.
fn take_answers(app: &mut AppCtx, s: &mut State) {
    for server in s.joining.clone() {
        let key = format!("join_listing:{server}");
        let state = app.client.with_state(|st| st.op(&key).cloned());
        match state {
            Some(OpState::Done) => {
                s.joining.remove(&server);
                app.client.clear_op(key);
                patch(s, server, |l| {
                    if !l.member {
                        l.member_count += 1;
                    }
                    l.member = true;
                    l.request = None;
                    l.retry_at = None;
                });
                app.nav.navigate(&Route::Server(server).path());
            }
            Some(OpState::Failed(error)) => {
                s.joining.remove(&server);
                app.client.clear_op(key);
                app.toasts.api_error(&error);
                s.outdated();
            }
            Some(OpState::Pending) => {}
            None => {
                s.joining.remove(&server);
            }
        }
    }
    let withdrawn = s
        .withdrawing
        .as_mut()
        .and_then(|(server, pending)| pending.take().map(|r| (*server, r)));
    if let Some((server, result)) = withdrawn {
        s.withdrawing = None;
        match result {
            Ok(()) => {
                patch(s, server, |l| {
                    l.request = None;
                    l.retry_at = None;
                });
                s.own.withdrawn(server);
                s.requests_version += 1;
            }
            Err(error) => {
                app.toasts.api_error(&error);
                s.outdated();
            }
        }
    }
    dialogs::take_answers(s);
}

/// The card for `server`'s listing reads it anew.
pub fn load_card(ctx: &egui::Context, server: Uuid) {
    with(ctx, |s| {
        s.card = Some(Card {
            server,
            listing: None,
            request: None,
            failed: None,
            stale: true,
        });
    });
}

/// `ListingCardHost`: the listing behind a clicked server tag, as a row of
/// the page with the same buttons. False once it closes, also by leading
/// to the server.
pub fn card(ctx: &egui::Context, app: &mut AppCtx, server: Uuid) -> bool {
    let languages = languages(ctx, app);
    let state = shared(ctx);
    let mut guard = state.lock();
    let s = &mut *guard;
    let joining = s.joining.contains(&server);
    take_answers(app, s);
    let Some(card) = s.card.as_mut().filter(|card| card.server == server) else {
        return false;
    };
    if let Some(result) = poll(&mut card.request) {
        match result {
            Ok(listing) => {
                card.listing = Some(listing);
                card.failed = None;
            }
            Err(error) => card.failed = Some(error),
        }
    }
    if card.stale && card.request.is_none() {
        card.stale = false;
        let http = app.client.http().clone();
        card.request = Some(Pending::spawn(app.client, async move {
            http.listing(server).await
        }));
    }
    let loading = card.request.is_some();
    let listing = card.listing.clone();
    // Taken out of the directory meanwhile, or not for this account: also
    // when an earlier answer is still there.
    let gone = card
        .failed
        .as_ref()
        .is_some_and(|error| error.status() == Some(404));
    let failed = card.failed.is_some();
    let joined = joining
        && !s.joining.contains(&server)
        && listing.as_ref().is_some_and(|listing| listing.member);
    let (mut retry, mut left) = (false, joined);
    // The request dialog over it gets Esc.
    let escape = s.request.is_some()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let title = texts::card_title();
    let shown = Modal::new("listing-card", title)
        .width(ModalWidth::Wide)
        .show(
            ctx,
            |ui| {
                let width = ui.available_width();
                let c = Theme::of(ui.ctx()).c;
                match listing {
                    _ if gone => {
                        let text = texts::card_unavailable();
                        let shown = text::label(ui, text, text::BODY, c.muted);
                        crate::widgets::announce(&shown, egui::Role::Label, text);
                    }
                    Some(listing) => left |= row(ui, app, s, &listing, &languages, width, false),
                    None if failed => {
                        let text = texts::card_load_failed();
                        retry = crate::widgets::load_error(ui, text, loading) && !loading;
                    }
                    None => crate::widgets::skeleton::rows(ui, 1),
                }
            },
            None,
        );
    if retry && let Some(card) = &mut s.card {
        card.stale = true;
        ctx.request_repaint();
    }
    if escape {
        dialogs::close(s);
    }
    dialogs::show(ctx, app, s);
    let open = !shown.close_requested && !left;
    if !open {
        dialogs::close(s);
        s.card = None;
    }
    open
}

fn content(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut State,
    languages: &[DirectoryLanguage],
    search: &DiscoverSearch,
    page: Rect,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    tools(ui, app, s, search, width);
    ui.add_space(space::S4);

    let loading = s.list.request.as_ref().is_some_and(|(_, o, _)| *o == 0);
    match (&s.list.rows, s.list.failed) {
        (None, Some(_)) => {
            if crate::widgets::load_error(ui, texts::page_load_failed(), loading) && !loading {
                read(app, s, search, 0);
            }
        }
        (None, None) => crate::widgets::skeleton::rows(ui, 4),
        (Some(rows), _) if rows.is_empty() => nothing_found(ui, app, s, search, page),
        (Some(rows), _) => {
            let rows = rows.clone();
            let top = ui.cursor().min.y;
            crate::widgets::rule_h(
                ui.painter(),
                c.border,
                ui.cursor().min.x..=ui.cursor().min.x + width,
                top,
            );
            ui.add_space(1.0);
            for listing in &rows {
                row(ui, app, s, listing, languages, width, true);
            }
            // The <ul aria-label>; hover-only, so its rows keep their clicks.
            let list = Rect::from_min_max(
                pos2(ui.cursor().min.x, top),
                pos2(ui.cursor().min.x + width, ui.cursor().min.y),
            );
            let list = ui.interact(list, Id::unique("gelabber-discover-list"), Sense::hover());
            crate::widgets::announce(&list, egui::Role::List, texts::page_list_label());
            let more = s.list.request.as_ref().is_some_and(|(_, o, _)| *o > 0);
            // A failed read shows under the rows: a further page tries that
            // page again, a refresh the first.
            if let Some(further) = s.list.failed {
                ui.add_space(20.0);
                let busy = more || loading;
                if crate::widgets::load_error(ui, texts::page_load_failed(), busy) && !busy {
                    match (further, s.list.next) {
                        (true, Some(next)) => read(app, s, search, next),
                        _ => read(app, s, search, 0),
                    }
                }
            } else if let Some(next) = s.list.next
                // The previous search's offset is not this one's, nor one
                // from before a refresh still on its way.
                && !loading
                && s.list.rows_key.as_ref() == Some(search)
            {
                ui.add_space(20.0);
                let clicked = ui
                    .allocate_ui_with_layout(
                        vec2(width, 36.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.add(
                                Button::new(texts::page_more())
                                    .pending(more.then_some(texts::page_more())),
                            )
                            .clicked()
                        },
                    )
                    .inner;
                if clicked && !more {
                    read(app, s, search, next);
                }
            }
        }
    }
}

/// Without a server to show: how to see more of them.
fn nothing_found(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut State,
    search: &DiscoverSearch,
    page: Rect,
) {
    enum Way {
        ClearSearch,
        AllTopics,
        AllLanguages,
        Create,
    }
    let mut ways = Vec::new();
    if search.q.is_some() {
        ways.push((Way::ClearSearch, texts::search_clear()));
    }
    if search.topic.is_some() {
        ways.push((Way::AllTopics, texts::filter_all_topics()));
    }
    if search.lang.is_some() {
        ways.push((Way::AllLanguages, texts::filter_all_languages()));
    }
    if ways.is_empty() {
        ways.push((Way::Create, gelabber_i18n::servers::create_title()));
    }
    let buttons = ways.iter().map(|(_, label)| Button::new(label)).collect();
    let rest = rest(ui, page);
    let Some(pressed) = empty(ui, rest, texts::page_empty(), buttons) else {
        return;
    };
    let mut next = search.clone();
    match ways[pressed].0 {
        Way::ClearSearch => {
            s.input.clear();
            s.typed.clear();
            next.q = None;
        }
        Way::AllTopics => next.topic = None,
        Way::AllLanguages => next.lang = None,
        Way::Create => {
            crate::screens::shell::dialogs::open_create(ui.ctx(), app);
            return;
        }
    }
    app.nav.replace(&Route::Discover(next).path());
}

/// One row over the list: the search, the filters and the way to the
/// account's own requests (GEL-150). In a narrow page the search has a row
/// of its own.
fn tools(ui: &mut Ui, app: &mut AppCtx, s: &mut State, search: &DiscoverSearch, width: f32) {
    let status = s.status.value.clone();
    let (languages, topics) = status.map_or_else(Default::default, |v| (v.languages, v.topics));
    let languages: Vec<(&str, &str)> = languages
        .iter()
        .filter(|l| l.listings > 0)
        .map(|l| (l.code.as_str(), l.name.as_str()))
        .collect();
    let has_listings = |key: &str| topics.iter().any(|t| t.key == key && t.listings > 0);
    let topics: Vec<(&str, &str)> = texts::TOPICS
        .into_iter()
        .filter(|key| has_listings(key))
        .filter_map(|key| Some((key, texts::topic(key)?)))
        .collect();
    // Without a choice there is nothing to filter by.
    let filters: Vec<Filter<'_>> = [
        Filter {
            name: texts::filter_language(),
            all: texts::filter_all_languages(),
            options: languages,
            chosen: search.lang.as_deref(),
        },
        Filter {
            name: texts::filter_topic(),
            all: texts::filter_all_topics(),
            options: topics,
            chosen: search.topic.as_deref(),
        },
    ]
    .into_iter()
    .filter(|f| !f.options.is_empty() || f.chosen.is_some())
    .collect();
    let own = Button::new(texts::own_title()).ghost();
    let widths: Vec<f32> = filters
        .iter()
        .map(|f| f.button().natural_width(ui))
        .collect();
    let beside = widths.iter().sum::<f32>() + own.natural_width(ui) + 3.0 * space::S2;
    let at = ui.cursor().min;
    let narrow = width - beside < SEARCH_MIN;
    let search_w = if narrow {
        width
    } else {
        (width - beside).min(SEARCH_MAX)
    };
    search_field(ui, s, search_w);
    let (mut x, y) = if narrow {
        ui.add_space(space::S2);
        (at.x, ui.cursor().top())
    } else {
        (at.x + search_w + space::S2, at.y + 2.0)
    };
    let mut next = search.clone();
    for (filter, w) in filters.iter().zip(widths) {
        let rect = Rect::from_min_size(pos2(x, y), vec2(w, control::MD));
        x = rect.right() + space::S2;
        if let Some(picked) = filter.show(ui, rect) {
            if filter.name == texts::filter_language() {
                next.lang = picked;
            } else {
                next.topic = picked;
            }
        }
    }
    let own_w = own.natural_width(ui);
    // At the row's end where there is room, else under the filters.
    let own_at = if x + own_w > at.x + width {
        pos2(at.x, y + control::MD + space::S1)
    } else {
        pos2(at.x + width - own_w, y)
    };
    let rect = Rect::from_min_size(own_at, vec2(own_w, control::MD));
    if ui.put(rect, own).clicked() {
        app.nav.navigate(&Route::OwnRequests.path());
    }
    let used = Rect::from_min_max(at, pos2(at.x + width, rect.bottom().max(at.y + 40.0)));
    ui.advance_cursor_after_rect(used);
    if next != *search {
        app.nav.replace(&Route::Discover(next).path());
    }
}

/// A filter of the list: a button with what is chosen, and its menu.
struct Filter<'a> {
    name: &'a str,
    /// What the button says while nothing is chosen, and the menu's first
    /// entry.
    all: &'a str,
    /// Value and label.
    options: Vec<(&'a str, &'a str)>,
    chosen: Option<&'a str>,
}

impl<'a> Filter<'a> {
    fn button(&self) -> Button<'a> {
        let label = self
            .options
            .iter()
            .find(|(value, _)| Some(*value) == self.chosen)
            .map_or(self.all, |(_, label)| label);
        Button::new(label).dropdown()
    }

    /// The new choice, once one was made.
    fn show(&self, ui: &mut Ui, rect: Rect) -> Option<Option<String>> {
        let button = ui.put(rect, self.button());
        ui.ctx().accesskit_node_builder(button.id, |node| {
            node.set_description(self.name.to_owned());
        });
        menu(ui, &button, |ui| {
            let all = std::iter::once((None, self.all));
            let options = self.options.iter().map(|(v, label)| (Some(*v), *label));
            let mut picked = None;
            for (value, label) in all.chain(options) {
                let icon = (value == self.chosen).then_some(Icon::Check);
                if menu::entry(ui, icon, label).clicked() {
                    picked = Some(value.map(str::to_owned));
                }
            }
            picked
        })
    }
}

/// `.discover-search`: 40px, the magnifier 12px in, the text after 38px.
fn search_field(ui: &mut Ui, s: &mut State, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let id = crate::widgets::field::field_id("discover-search");
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, 40.0));
    let focused = ui.memory(|m| m.has_focus(id));
    let shown = snap(ui.ctx(), rect);
    let painter = ui.painter().clone();
    crate::widgets::field_box(&painter, shown, &theme, focused, false);
    icons::paint_centered(
        &painter,
        Icon::Search,
        Rect::from_center_size(
            pos2(rect.left() + 12.0 + 8.0, rect.center().y),
            vec2(16.0, 16.0),
        ),
        16.0,
        c.muted,
    );
    let color = c.text;
    let mut layouter = move |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
        let mut job = egui::text::LayoutJob::single_section(
            buf.as_str().to_owned(),
            text::BODY.format(color),
        );
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let inner = rect.shrink(1.0);
    let edit = egui::TextEdit::singleline(&mut s.input)
        .id(id)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 38,
            right: 11,
            top: 9,
            bottom: 7,
        }))
        .desired_width(inner.width())
        .min_size(inner.size())
        .align(egui::Align2::LEFT_TOP)
        .char_limit(DiscoverSearch::QUERY_MAX)
        .layouter(&mut layouter)
        .hint_text(egui::text::LayoutJob::single_section(
            texts::page_search().to_owned(),
            text::BODY.format(c.subtle),
        ));
    let response = ui
        .scope_builder(UiBuilder::new().max_rect(inner), |ui| edit.show(ui))
        .inner
        .response
        .response
        .accessible_name(texts::page_search());
    if response.changed() {
        s.changed_at = ui.input(|i| i.time);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    ui.advance_cursor_after_rect(rect);
}

/// `DiscoverRow`: the tile, name, description and "Deutsch · Musik
/// · 48 Mitglieder", the button and the "…"; with `ruled` a line under it.
/// Whether "Öffnen" led to the server.
fn row(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut State,
    listing: &Listing,
    languages: &[DirectoryLanguage],
    width: f32,
    ruled: bool,
) -> bool {
    let action = action(listing);
    let joining = s.joining.contains(&listing.server_id);
    let parts = Parts { menu: true, ruled };
    let (response, more) = draw_row(ui, app, listing, languages, width, joining, parts);
    if let Some((more, more_response)) = more
        && (more_response.clicked() || row_menu::menu_key(ui, &more_response))
    {
        row_menu::open(
            ui.ctx(),
            Owner::Listing(
                listing.server_id,
                listing.name.clone(),
                listing.request == Some(RequestState::Pending),
            ),
            more,
            Some(more_response.id),
        );
    }
    if response.clicked() {
        match action {
            Action::Open => app.nav.navigate(&Route::Server(listing.server_id).path()),
            Action::Join if !joining => {
                s.joining.insert(listing.server_id);
                app.client.join_listing(listing.server_id);
            }
            Action::Request => dialogs::open_request(s, listing),
            _ => {}
        }
    }
    response.clicked() && action == Action::Open
}

/// A row as others see it in Entdecken, for the server settings'
/// "Vorschau": drawn as on the page, but its buttons take no input and
/// screen readers skip it (`inert` on the web).
pub fn preview(ui: &mut Ui, app: &AppCtx, listing: &Listing, languages: &[DirectoryLanguage]) {
    let width = ui.available_width();
    let opacity = ui.opacity();
    ui.scope(|ui| {
        ui.disable();
        ui.ctx()
            .accesskit_node_builder(ui.unique_id(), |node| node.set_hidden());
        // Disabled, but painted as it is.
        ui.set_opacity(opacity);
        let parts = Parts {
            menu: false,
            ruled: true,
        };
        draw_row(ui, app, listing, languages, width, false, parts);
    });
}

/// What members read about their own server while strangers find it in the
/// directory (GEL-168).
pub fn listed_notice(mode: JoinMode) -> &'static str {
    match mode {
        JoinMode::Open => texts::listed_open(),
        JoinMode::Request => texts::listed_request(),
    }
}

/// The languages `GET /api/directory` names, once it answered.
pub fn languages(ctx: &egui::Context, app: &AppCtx) -> Vec<DirectoryLanguage> {
    enabled(ctx, app);
    with(ctx, |s| {
        s.status
            .value
            .as_ref()
            .map(|v| v.languages.clone())
            .unwrap_or_default()
    })
}

/// What a row has beside its text and button.
#[derive(Clone, Copy)]
struct Parts {
    /// The "…" (a row without `onReport` has none).
    menu: bool,
    /// The line under it, which parts the rows of a list.
    ruled: bool,
}

/// A server's tile as in the rail, but square (`.discover-tile`).
fn tile(ui: &Ui, app: &AppCtx, tile: Rect, server: Uuid, name: &str, icon: Option<&str>) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let painter = ui.painter();
    let texture = icon.and_then(|url| match app.images.get(ui.ctx(), url) {
        ImageState::Ready(texture) => Some(texture),
        _ => None,
    });
    match texture {
        Some(texture) => {
            painter.add(
                egui::epaint::RectShape::filled(tile, corner(theme.radius.lg), Color32::WHITE)
                    .with_texture(
                        texture.id(),
                        crate::images::cover_uv(texture.resolution_vec2(), tile.size()),
                    ),
            );
        }
        None => {
            let id = server.to_string();
            painter.rect_filled(tile, corner(theme.radius.lg), theme.tile(tile_tone(&id)));
            let letters = Block::single(
                ui,
                &tile_initials(name),
                text::glyph(tile.width() / 3.0),
                c.text,
            );
            letters.paint(
                painter,
                pos2(
                    tile.center().x - letters.width() / 2.0,
                    tile.center().y - letters.height() / 2.0,
                ),
            );
        }
    }
}

/// Paints a row and places its button and the "…": the button's response,
/// and where the "…" sits with its response.
fn draw_row(
    ui: &mut Ui,
    app: &AppCtx,
    listing: &Listing,
    languages: &[DirectoryLanguage],
    width: f32,
    joining: bool,
    Parts { menu, ruled }: Parts,
) -> (egui::Response, Option<(Rect, egui::Response)>) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let left = ui.cursor().min.x;
    let top = ui.cursor().min.y;
    let action = action(listing);
    let label = match action {
        Action::Open => texts::actions_open(),
        Action::Join => texts::actions_join(),
        Action::Request => texts::actions_request(),
        Action::Requested => texts::actions_requested(),
        Action::Declined => texts::actions_declined(),
    };
    let mut widget = Button::new(label);
    widget = match action {
        Action::Join => widget.pending(joining.then_some(texts::actions_joining())),
        Action::Requested => widget.disabled(true),
        // Focusable, so its tooltip shows on keyboard focus too.
        Action::Declined => widget.unavailable_focusable(),
        _ => widget,
    };
    let button_w = widget.natural_width(ui);
    let menu_w = if menu { space::S2 + 32.0 } else { 0.0 };
    let stacked = width < STACKED;
    let picture = if stacked { TILE_SMALL } else { TILE };
    let x = left + picture + space::S4;
    let text_w = if stacked {
        width - picture - space::S4
    } else {
        width - picture - 2.0 * space::S4 - button_w - menu_w
    }
    .max(40.0);
    let language = languages
        .iter()
        .find(|l| l.code == listing.language)
        .map_or(listing.language.as_str(), |l| l.name.as_str());
    let members = texts::row_members(listing.member_count.max(0) as u64);
    let topic = texts::topic(&listing.topic).unwrap_or(&listing.topic);
    let meta = texts::row_meta(language, topic, &members);
    let name = Block::wrapped(ui, &listing.name, text::TITLE_SM, c.text, text_w);
    let description = Block::wrapped(ui, &listing.description, text::BODY, c.text, text_w);
    let meta = Block::wrapped(ui, &meta, text::META, c.muted, text_w);
    let text_h = name.height() + 1.0 + description.height() + 1.0 + meta.height();
    let inner_h = text_h.max(picture);
    let buttons_h = if stacked {
        space::S2 + control::MD
    } else {
        0.0
    };
    let height = 14.0 + inner_h + buttons_h + 13.0 + 1.0;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    let mid = top + 14.0 + inner_h / 2.0;
    let painter = ui.painter().clone();
    if ruled {
        crate::widgets::rule_h(&painter, c.border, left..=left + width, rect.bottom() - 1.0);
    }

    // Beside text of many lines the picture stands at its top.
    let at = pos2(left, top + 14.0);
    let at = Rect::from_min_size(at, egui::Vec2::splat(picture));
    let icon = listing.icon_url.as_deref();
    tile(ui, app, at, listing.server_id, &listing.name, icon);

    let mut y = top + 14.0 + (picture - text_h).max(0.0) / 2.0;
    let heading = ui.interact(
        Rect::from_min_size(pos2(x, y), name.size()),
        Id::unique(("gelabber-discover-name", listing.server_id)),
        Sense::hover(),
    );
    crate::widgets::announce(&heading, egui::Role::Heading, &listing.name);
    name.paint(&painter, pos2(x, y));
    y += name.height() + 1.0;
    description.paint(&painter, pos2(x, y));
    y += description.height() + 1.0;
    meta.paint(&painter, pos2(x, y));

    // The button and the "…" at the right edge, or under the text.
    let (button_x, mid) = if stacked {
        (x, rect.bottom() - 14.0 - control::MD / 2.0)
    } else {
        (left + width - menu_w - button_w, mid)
    };
    let more = menu.then(|| {
        let more_x = button_x + button_w + space::S2;
        let more = Rect::from_min_size(pos2(more_x, mid - 16.0), vec2(32.0, 32.0));
        let menu_label = texts::actions_more(&listing.name);
        let response = ui.add(
            IconButton::new(Icon::More, &menu_label)
                .size(32.0)
                .icon_size(18.0)
                .at(more),
        );
        (more, response)
    });
    let button = Rect::from_min_size(pos2(button_x, mid - 18.0), vec2(button_w, 36.0));
    // Calm in a list of many; under the pointer it is the main one.
    let widget = if action == Action::Join && ui.rect_contains_pointer(button) {
        widget.primary()
    } else {
        widget
    };
    let response = ui.put(button, widget.width(button_w));
    if action == Action::Declined
        && let Some(at) = listing.retry_at
    {
        let until = texts::actions_declined_until(&crate::rules::format_day(at));
        response
            .ctx
            .accesskit_node_builder(response.id, |node| node.set_description(until.clone()));
        Tooltip::new(texts::actions_declined())
            .detail(Some(&until))
            .on_hover_or_focus(&response, Side::Above);
    }
    // Last: the placed button and "…" moved the cursor to their bottom.
    ui.allocate_rect(rect, Sense::hover());
    (response, more)
}

/// The row menu's "Anfrage zurückziehen".
pub fn withdraw(ctx: &egui::Context, app: &AppCtx, server: Uuid) {
    with(ctx, |s| start_withdrawal(app, s, server));
}

/// One at a time, as the web's entry is disabled while one runs.
fn start_withdrawal(app: &AppCtx, s: &mut State, server: Uuid) {
    if s.withdrawing.is_some() {
        return;
    }
    let http = app.client.http().clone();
    let pending = Pending::spawn(
        app.client,
        async move { http.withdraw_request(server).await },
    );
    s.withdrawing = Some((server, pending));
}
