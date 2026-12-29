//! Server settings: a list of pages beside the page itself, each for whom
//! [`Page::shown`] says. The page is the address's fragment, so links, Back
//! and a repeated notification lead there. Where the window folds the list
//! away, list and page are two levels.

mod account_form;
mod audit;
mod bans;
mod bots;
mod bulk;
mod card;
mod dates;
mod description;
mod directory;
mod emoji;
mod emoji_image;
mod flags;
mod greeting;
mod handover;
mod hierarchy;
mod invites;
mod join_question;
mod join_requests;
mod leave;
mod members;
mod moderation;
mod pages;
mod pictures;
mod profile;
mod prune;
pub(crate) mod roles;
mod rows;
mod rules;
mod safety;
mod server_text;
mod stats;
mod template;
#[cfg(test)]
mod testing;
pub(crate) mod transfer;
pub(crate) mod typed_name;
pub(crate) mod webhooks;

use std::sync::Arc;

use egui::{Id, Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ApiError, DirectoryLanguage, OpState, Permission, Role, ServerDetail};
use gelabber_i18n::{common, server_settings as texts};
use parking_lot::Mutex;
use uuid::Uuid;

pub(crate) use self::dates::medium_date;
pub(crate) use self::hierarchy::link_roles;
pub(crate) use self::invites::invite_line;
pub(crate) use self::pages::{Page, roles_href};
pub(crate) use self::roles::permission_labels;
use crate::app::AppCtx;
use crate::route::Route;
use crate::rules::FormErrors;
use crate::screens::layout;
use crate::screens::settings::controls;
use crate::screens::settings::{close, ensure_workspace};
use crate::task::Pending;
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::page_nav::{self, PageGroup, PageLink, PageNav, PageNavEvent};
use crate::widgets::save_bar::{SaveBar, SaveBarEvent};

type Load<T> = Option<Pending<Result<T, ApiError>>>;

/// The one width of forms and the one of lists.
const FORM_WIDTH: f32 = 560.0;
const LIST_WIDTH: f32 = controls::MEASURE;
/// How long the first page waits for what may be open, before it is the
/// next one.
const UNDECIDED_SECS: f64 = 0.6;

#[derive(Default)]
struct State {
    server: Option<Uuid>,
    /// When the visit began, on egui's clock and by the wall.
    entered: f64,
    opened_at: f64,
    /// The last frame that showed the settings: a visit ends once one did
    /// not.
    shown_in: u64,
    /// The pages the caller sees.
    pages: Vec<Page>,
    /// Whether the instance has yet to say that it runs a directory.
    directory_unanswered: bool,
    /// A page something on this one leads to.
    go: Option<Page>,
    /// The leave question's "Speichern" runs: these pages were sent.
    saving_to_leave: Vec<Page>,

    requests: join_requests::JoinRequests,
    flags: flags::Flags,
    profile: profile::Profile,
    greeting: greeting::Greeting,
    emoji: emoji::Emoji,
    members: members::Members,
    moderation: moderation::Moderation,
    prune: Option<prune::Dialog>,
    roles: roles::Roles,
    invites: invites::Invites,
    safety: safety::Safety,
    bans: bans::Bans,
    audit: audit::Audit,
    directory: directory::Directory,
    bots: bots::Bots,
    webhooks: webhooks::Webhooks,
    stats: stats::Stats,
    template: template::Template,
    handover: handover::Handover,
}

/// What the pages are drawn from in one frame.
struct View<'a> {
    detail: &'a ServerDetail,
    /// Whether the instance runs a directory, once it answered.
    directory: Option<bool>,
    languages: &'a [DirectoryLanguage],
}

impl State {
    /// Whether a text on `page` differs from what is saved.
    fn unsaved(&self, page: Page, detail: &ServerDetail) -> bool {
        match page {
            Page::Profile => self.profile.unsaved(&detail.server, &self.directory),
            Page::Greeting => self.greeting.unsaved(),
            Page::Invites => self.invites.approval.unsaved(&detail.server),
            Page::Safety => self.safety.unsaved(),
            Page::Directory => self.directory.unsaved(&detail.server),
            _ => false,
        }
    }

    fn saving(&self, page: Page) -> bool {
        match page {
            Page::Profile => self.profile.saving(),
            Page::Greeting => self.greeting.saving(),
            Page::Invites => self.invites.approval.saving(),
            Page::Safety => self.safety.saving(),
            Page::Directory => self.directory.saving(),
            _ => false,
        }
    }

    /// Why the last save was refused, where no field of `page` says it.
    fn refusal(&self, page: Page) -> Option<&str> {
        match page {
            Page::Profile => self.profile.refusal(),
            Page::Greeting => self.greeting.refusal(),
            Page::Invites => self.invites.approval.refusal(),
            Page::Safety => self.safety.refusal(),
            Page::Directory => self.directory.refusal(),
            _ => None,
        }
    }

    /// Sends what is unsaved on `page`, or marks what the server would
    /// refuse; whether something is on its way.
    fn save(&mut self, app: &AppCtx, page: Page, view: &View<'_>) -> bool {
        if self.saving(page) {
            return true;
        }
        match page {
            Page::Profile => self.profile.save(app, view.detail, &self.directory),
            Page::Greeting => self.greeting.save(app, view.detail),
            Page::Invites => self.invites.approval.save(app, &view.detail.server),
            Page::Safety => self.safety.save(app, view.detail.server.id),
            Page::Directory => self.directory.save(app, view),
            _ => {}
        }
        self.saving(page)
    }

    fn discard(&mut self, page: Page) {
        match page {
            Page::Profile => self.profile.discard(),
            Page::Greeting => self.greeting.discard(),
            Page::Invites => self.invites.approval.discard(),
            Page::Safety => self.safety.discard(),
            Page::Directory => self.directory.discard(),
            _ => {}
        }
    }

    fn unsaved_pages(&self, detail: &ServerDetail) -> Vec<Page> {
        let mut pages = self.pages.clone();
        pages.retain(|page| self.unsaved(*page, detail));
        pages
    }

    /// Loads what the pages the caller sees show, and takes the answers.
    fn poll(&mut self, ui: &Ui, app: &mut AppCtx, view: &View<'_>) {
        let detail = view.detail;
        let server = detail.server.id;
        let manage = detail.server.can(Permission::ManageServer);
        let owner = detail.server.role == Role::Owner;
        let pages = self.pages.clone();
        let shows = |page: Page| pages.contains(&page);

        self.profile.poll(ui, app, &mut self.directory);
        self.greeting.poll(ui, app, server);
        if shows(Page::Invites) {
            self.invites.poll(ui, app, detail);
        }
        // How members joined: for who sees the bans, the same right
        // (GEL-166).
        members::poll_joins(app, &mut self.members, detail, shows(Page::Bans));
        self.bots.poll(ui, app, server, shows(Page::Bots));
        if shows(Page::Bots) {
            self.webhooks.poll(ui, app, server);
        }
        roles::confirm_answers(ui, app, &mut self.roles, detail);
        roles::poll(ui, app, &mut self.roles, detail);
        let mut banned = self.members.bulk.poll(ui, app, detail);
        banned |= self.moderation.poll(ui, app, server);
        // Who moderates answers the requests, whoever else reads reports.
        if shows(Page::Bans) {
            banned |= self.requests.poll(ui, app, server);
            self.bans.poll(ui, app, server, banned);
            if self.bans.take_revoked() && shows(Page::Invites) {
                self.invites.reload(app, server);
            }
        }
        let listing = owner && view.directory == Some(true);
        self.directory.poll(ui, app, detail, listing);
        audit::poll_loads(app, &mut self.audit, server, shows(Page::Audit));
        let flags = detail.server.moderates_flags();
        flags::poll_loads(ui, app, &mut self.flags, server, flags);
        let reads = manage || shows(Page::Bans);
        safety::poll_loads(ui, app, &mut self.safety, server, reads);
        template::poll_loads(ui, app, &mut self.template, server, owner);
        stats::poll_loads(app, &mut self.stats, server, shows(Page::Stats));
    }

    /// What waits on [`Page::Open`].
    fn open(&self) -> u64 {
        self.requests.pending().unwrap_or(0) + self.flags.open().unwrap_or(0)
    }

    /// The page to begin with: what waits, else the first page that is
    /// always the same. `None` while nobody knows yet what waits.
    fn first_page(&self, now: f64) -> Option<Page> {
        if !self.pages.contains(&Page::Open) {
            return self.pages.first().copied();
        }
        if self.open() > 0 {
            return Some(Page::Open);
        }
        let asked = !self.pages.contains(&Page::Bans) || self.requests.answered();
        ((asked && self.flags.answered()) || now - self.entered > UNDECIDED_SECS)
            .then(|| self.pages[1])
    }

    /// Everything open over the pages.
    fn dialogs(&mut self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let ctx = ui.ctx().clone();
        let server = detail.server.id;
        self.invites.dialog(ui, app, server);
        self.handover.dialogs(&ctx, app, detail);
        if let Some(dialog) = &mut self.prune
            && !dialog.show(&ctx, app, server)
        {
            self.prune = None;
        }
        self.emoji.dialog(&ctx, app, server);
        self.bots.dialogs(&ctx, app, server);
        self.webhooks.dialogs(&ctx, app, detail);
        template::dialog(&ctx, app, &mut self.template, server);
        self.members.dialogs(&ctx, app, detail);
    }
}

fn state(ctx: &egui::Context) -> Arc<Mutex<State>> {
    let id = Id::unique("gelabber-server-settings");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(State::default())))
            .clone()
    })
}

/// Where [`open_role`] leaves the role to choose.
fn role_asked() -> Id {
    Id::unique("gelabber-server-settings-role")
}

/// Opens Server settings › Rollen of `server` with `role` chosen (`None`:
/// "Alle Mitglieder"), where "Beenden" of a preview goes back to
/// (GEL-110).
pub(crate) fn open_role(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, role: Option<Uuid>) {
    ctx.data_mut(|d| d.insert_temp(role_asked(), (server, role)));
    app.nav.navigate(&Page::Roles.href(server));
}

/// Begins a visit: lists, drafts and the clock the expiry texts count from
/// start afresh. Another page of the open settings is no new visit: what is
/// typed stays (GEL-134).
fn enter(ctx: &egui::Context, app: &mut AppCtx, s: &mut State, detail: &ServerDetail) {
    let server = detail.server.id;
    let frame = ctx.cumulative_frame_nr();
    if s.server != Some(server) || s.shown_in + 1 < frame {
        // A dialog left open on the last visit goes with it.
        s.invites.leave(app);
        *s = State {
            server: Some(server),
            entered: ctx.input(|i| i.time),
            opened_at: chrono::Utc::now().timestamp_millis() as f64,
            ..State::default()
        };
    }
    s.shown_in = frame;
    // Before the pages: an answer that comes in between is in them.
    s.directory_unanswered = crate::screens::discover::enabled(ctx, app).is_none();
    s.pages = pages::shown(&detail.server, crate::screens::discover::answered(ctx, app));
    // The address says which page; a link that names it again needs nothing.
    app.nav.take_part();
    // "Beenden" of a preview chose a role to come back to (GEL-110).
    if let Some(role) = ctx.data_mut(|d| d.remove_temp::<(Uuid, Option<Uuid>)>(role_asked()))
        && role.0 == server
    {
        s.roles.choose(role.1);
    }
}

/// The page the address names, if the caller sees it.
fn named(app: &AppCtx, s: &State) -> Option<Page> {
    Page::of_fragment(&app.nav.location().fragment).filter(|page| s.pages.contains(page))
}

/// Whether the settings of `server` have a list of pages: whoever only sees
/// the members has none.
pub(crate) fn has_pages(app: &AppCtx, server: Uuid) -> bool {
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    detail.is_none_or(|detail| pages::shown(&detail.server, None).len() > 1)
}

fn groups(s: &State, detail: &ServerDetail) -> Vec<PageGroup> {
    let mut groups: Vec<PageGroup> = Vec::new();
    let mut last = None;
    for (page, group) in pages::PAGES {
        if !s.pages.contains(&page) {
            continue;
        }
        let label = group.map(|label| label());
        if groups.is_empty() || last != label {
            groups.push(PageGroup {
                label: label.map(str::to_owned),
                links: Vec::new(),
            });
        }
        last = label;
        let mut link = PageLink::new(page.id(), page.label());
        if page == Page::Open {
            link.count = s.open();
            link.note = (link.count > 0).then(|| open_note(s));
        }
        if s.unsaved(page, detail) {
            link.dot = true;
            link.note = Some(common::unsaved().into());
        }
        if let Some(group) = groups.last_mut() {
            group.links.push(link);
        }
    }
    groups
}

/// "2 offene Beitrittsanfragen, 1 Meldung", for a screen reader.
fn open_note(s: &State) -> String {
    let requests = s.requests.pending().map(texts::join_requests_count);
    let flags = s.flags.open().map(texts::flags_count);
    requests
        .into_iter()
        .chain(flags)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The list of pages in the column of the channel list.
pub fn sidebar(ui: &mut Ui, app: &mut AppCtx, server: Uuid) {
    let ctx = ui.ctx().clone();
    let Some(detail) = app.client.with_state(|s| s.detail(server).cloned()) else {
        return;
    };
    let shared = state(&ctx);
    let mut s = shared.lock();
    enter(&ctx, app, &mut s, &detail);
    let current = named(app, &s);
    list(ui, app, &s, &detail, current);
}

/// The list; draws into `ui.max_rect()`.
fn list(ui: &mut Ui, app: &mut AppCtx, s: &State, detail: &ServerDetail, current: Option<Page>) {
    let server = detail.server.id;
    let groups = groups(s, detail);
    let nav = PageNav::new(
        ("server-settings", server),
        &detail.server.name,
        texts::nav_back(),
        &groups,
    );
    match nav.current(current.map(Page::id)).show(ui) {
        Some(PageNavEvent::Open(id)) => {
            if let Some(page) = Page::of_id(id) {
                app.nav.navigate(&page.href(server));
            }
        }
        Some(PageNavEvent::Back) => close::server_settings(ui.ctx(), app, server),
        None => {}
    }
}

/// The server settings page: header and body, drawn into `ui.max_rect()`.
pub fn page(ui: &mut Ui, app: &mut AppCtx, server: Uuid) {
    let ctx = ui.ctx().clone();
    ensure_workspace(app, &ctx);
    crate::screens::settings::apply_preferences(&ctx, app.client, None);
    app.client.open_server(server);
    let rect = ui.max_rect();
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    let Some(detail) = detail else {
        controls::header(ui, rect, "", None);
        let failed = app
            .client
            .with_state(|s| matches!(s.op(&format!("server:{server}")), Some(OpState::Failed(_))));
        if failed {
            load_error(ui, app, rect, server);
        }
        if close::button(ui, rect) || close::escape(&ctx) {
            close::server_settings(&ctx, app, server);
        }
        return;
    };
    let shared = state(&ctx);
    let mut s = shared.lock();
    enter(&ctx, app, &mut s, &detail);
    let directory = crate::screens::discover::answered(&ctx, app);
    let listing = [Page::Directory, Page::Audit];
    let languages = if directory == Some(true) && listing.iter().any(|p| s.pages.contains(p)) {
        crate::screens::discover::languages(&ctx, app)
    } else {
        Vec::new()
    };
    let view = View {
        detail: &detail,
        directory,
        languages: &languages,
    };
    let st = &mut *s;
    st.poll(ui, app, &view);

    // Folded, the list is a level of its own; the only page has none.
    let levels = layout::collapsed(&ctx) && st.pages.len() > 1;
    let page = named(app, st);
    // An answer can have led away from the settings in this frame.
    let here = *app.nav.route() == Route::ServerSettings(server);
    // "Verzeichnis" is among the pages once the instance has answered.
    let unanswered = detail.server.role == Role::Owner
        && Page::of_fragment(&app.nav.location().fragment) == Some(Page::Directory)
        && st.directory_unanswered;
    if page.is_none()
        && here
        && !levels
        && !unanswered
        && let Some(first) = st.first_page(ctx.input(|i| i.time))
    {
        app.nav.replace(&first.href(server));
        ctx.request_repaint();
    }
    let entrance = page_nav::enter(
        &ctx,
        ("server-settings", server),
        page.map_or("", Page::id),
        levels.then_some(u8::from(page.is_some())),
    );
    let mut closing = false;
    match page {
        Some(page) => {
            controls::header(ui, rect, page.label(), None);
            if levels && back_button(ui, rect) {
                app.nav.replace(&format!("/s/{server}/settings"));
            }
            let bar = Rect::from_min_size(rect.min, vec2(rect.width(), layout::HEADER_HEIGHT));
            let id = egui::Id::unique("server-settings-title");
            let title = ui.interact(bar, id, egui::Sense::hover());
            crate::widgets::announce(&title, egui::Role::Heading, page.label());
            closing = close::button(ui, rect);
            body(ui, app, st, &view, page, entrance);
        }
        None if levels => {
            let mut level =
                ui.new_child(UiBuilder::new().max_rect(rect.translate(vec2(entrance.shift, 0.0))));
            level.multiply_opacity(entrance.shown);
            crate::gradient::paint_page(level.painter(), rect);
            list(&mut level, app, st, &detail, None);
            closing = close::button(ui, rect);
        }
        None => {
            controls::header(ui, rect, "", None);
            closing |= close::button(ui, rect);
        }
    }
    if let Some(to) = st.go.take() {
        app.nav.navigate(&to.href(server));
        ctx.request_repaint();
    }
    st.dialogs(ui, app, &detail);
    app.nav.set_unsaved(!st.unsaved_pages(&detail).is_empty());
    leave::question(&ctx, app, st, &view);
    drop(s);
    if closing || close::escape(&ctx) {
        close::server_settings(&ctx, app, server);
    }
    controls::show_confirm(&ctx);
}

/// "Zurück" to the list, where the channel list's button stands on other
/// pages.
fn back_button(ui: &mut Ui, rect: Rect) -> bool {
    let size = crate::theme::control::SM;
    let at = Rect::from_min_size(
        pos2(
            rect.left() + space::S3,
            rect.top() + (layout::HEADER_HEIGHT - size) / 2.0,
        ),
        egui::Vec2::splat(size),
    );
    let button = crate::widgets::IconButton::new(crate::icons::Icon::Chevron, common::back());
    ui.add(button.turned(1).at(at)).clicked()
}

/// `page` under its header, over the bar that saves its texts.
fn body(
    ui: &mut Ui,
    app: &mut AppCtx,
    st: &mut State,
    view: &View<'_>,
    page: Page,
    entrance: page_nav::Entrance,
) {
    let ctx = ui.ctx().clone();
    let rect = ui.max_rect();
    let server = view.detail.server.id;
    let (unsaved, saving) = (st.unsaved(page, view.detail), st.saving(page));
    let refusal = st.refusal(page).map(str::to_owned);
    let bar = SaveBar::new(("server-settings", server, page.id()), unsaved, saving)
        .error(refusal.as_deref());
    let top = rect.top() + layout::HEADER_HEIGHT;
    let room = Rect::from_min_max(
        pos2(rect.left(), top),
        pos2(rect.right(), rect.bottom() - bar.height(&ctx)),
    );
    let place = room.translate(vec2(entrance.shift, 0.0));
    let mut content = ui.new_child(UiBuilder::new().max_rect(place));
    content.set_clip_rect(room.intersect(ui.clip_rect()));
    content.multiply_opacity(entrance.shown);
    let pad = if room.width() < 600.0 {
        space::S4
    } else {
        space::S8
    };
    let mut submitted = false;
    if page == Page::Roles {
        let place = place.shrink2(vec2(pad, 0.0));
        roles::page(&mut content, app, &mut st.roles, view.detail, place);
    } else {
        let width = match page {
            Page::Profile | Page::Greeting | Page::Invites | Page::Safety | Page::Directory => {
                FORM_WIDTH
            }
            _ => LIST_WIDTH,
        };
        let id = ("server", server, page.id());
        controls::scroll(&mut content, place, id, None, |ui| {
            let left = ui.cursor().min.x;
            let full = ui.available_width();
            ui.add_space(space::S6);
            let inner = Rect::from_min_size(
                pos2(left + pad, ui.cursor().min.y),
                vec2(width.min(full - 2.0 * pad).max(0.0), f32::INFINITY),
            );
            let mut col = ui.new_child(
                UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            col.spacing_mut().item_spacing = egui::Vec2::ZERO;
            submitted = contents(&mut col, app, st, view, page);
            ui.advance_cursor_after_rect(Rect::from_min_max(
                pos2(left, inner.top()),
                pos2(left + full, col.min_rect().bottom() + space::S10),
            ));
        });
    }
    let event = bar.show(ui, rect);
    if event == Some(SaveBarEvent::Discard) {
        st.discard(page);
    } else if (submitted && unsaved) || event == Some(SaveBarEvent::Save) {
        st.save(app, page, view);
        ctx.request_repaint();
    }
}

/// What `page` holds; true once Enter in one of its fields asks to save.
fn contents(ui: &mut Ui, app: &mut AppCtx, st: &mut State, view: &View<'_>, page: Page) -> bool {
    let detail = view.detail;
    let server = detail.server.id;
    let manage = detail.server.can(Permission::ManageServer);
    match page {
        Page::Open => {
            let requests = st.pages.contains(&Page::Bans);
            if requests {
                st.requests.section(ui, app, server);
            }
            if detail.server.moderates_flags() {
                if requests {
                    ui.add_space(space::S8);
                }
                flags::section(ui, app, &mut st.flags, detail);
            }
        }
        Page::Profile => return profile::section(ui, app, st, detail),
        Page::Greeting => st.greeting.section(ui, app, detail),
        Page::Emoji => emoji::section(ui, app, &mut st.emoji, detail),
        Page::Members => members::section(ui, app, st, detail),
        // Draws its own columns.
        Page::Roles => {}
        Page::Invites => return invites::section(ui, app, st, detail),
        Page::Safety => return safety::section(ui, app, &mut st.safety, detail),
        Page::Bans => st.bans.section(ui, app, server, manage),
        Page::Audit => audit::section(ui, app, &mut st.audit, detail, view.languages),
        Page::Directory => return directory::section(ui, app, st, view),
        Page::Bots => {
            if bots::section(ui, app, &mut st.bots, &mut st.roles, detail) {
                st.go = Some(Page::Roles);
            }
            ui.add_space(space::S8);
            st.webhooks.section(ui, app, detail);
        }
        Page::Stats => stats::section(ui, app, &mut st.stats, detail),
        Page::Handover => handover::section(ui, app, st, detail),
    }
    false
}

/// A refused save leads to its first refused field: `response`, once that is
/// one of `fields`, takes the focus and comes into view.
fn lead_to(errors: &mut FormErrors, fields: &[&str], response: &egui::Response) {
    if errors.focus.as_deref().is_some_and(|f| fields.contains(&f)) {
        errors.focus = None;
        response.request_focus();
        response.scroll_to_me(None);
    }
}

/// A heading over one of several parts of a page.
fn part(ui: &mut Ui, title: &str) {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let style = text::UI.weight(600.0);
    let block = crate::text::Block::wrapped(ui, title, style, theme.c.text, width);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, block.height()), egui::Sense::hover());
    block.paint(ui.painter(), rect.min);
    crate::widgets::announce(&response, egui::Role::Heading, title);
    ui.add_space(space::S3);
}

/// A muted sentence that screen readers read out: what a list says while it
/// has nothing to show.
fn hint(ui: &mut Ui, s: &str) {
    let rect = controls::hint(ui, s);
    let id = ui.scope_id().with(("hint", s));
    let said = ui.interact(rect, id, egui::Sense::hover());
    crate::widgets::announce(&said, egui::Role::Label, s);
}

fn load_error(ui: &mut Ui, app: &AppCtx, rect: Rect, server: Uuid) {
    let area = Rect::from_min_size(
        pos2(
            rect.left() + space::S6,
            rect.top() + layout::HEADER_HEIGHT + space::S6,
        ),
        vec2((rect.width() - 2.0 * space::S6).max(0.0), 200.0),
    );
    controls::place(ui, UiBuilder::new().max_rect(area), |ui| {
        if crate::widgets::load_error(ui, texts::load_failed(), false) {
            app.client.refresh_server(server);
        }
    });
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_directory;
#[cfg(test)]
mod tests_members;
#[cfg(test)]
mod tests_moderation;
#[cfg(test)]
mod tests_roles;
