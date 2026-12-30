//! The settings: a list of eight areas with a search over it, and the page
//! of one area or of what lies under it.

pub mod about;
mod animated_avatar;
pub mod appearance;
pub mod badges;
pub(crate) mod bio;
pub mod card;
mod card_editor;
pub mod card_style;
mod chat;
pub(crate) mod close;
pub(crate) mod color_field;
pub mod controls;
pub mod desktop_app;
mod device_approval;
pub(crate) mod devices;
mod email;
pub mod feedback;
pub(crate) mod in_place;
mod leaving;
pub mod locale;
pub mod media;
pub mod messages;
pub mod notifications;
pub(crate) mod pages;
mod passkeys;
pub mod prefs;
pub mod privacy;
pub mod profile;
mod recent_avatars;
pub(crate) mod search;
mod section;
pub mod security;
pub mod shortcuts;
pub mod sign_in;
pub mod sounds;
#[cfg(test)]
mod tests_drawn;
#[cfg(test)]
mod tests_pages;
#[cfg(test)]
mod tests_security;
pub mod text_size;
pub mod themes;
mod two_factor;

use std::sync::Arc;

use egui::{Id, Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{OpState, User};
use gelabber_i18n::settings as texts;
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::route::Route;
use crate::screens::layout;
use crate::theme::space;
use crate::widgets::page_nav::{self, PageGroup, PageLink, PageNav, PageNavEvent, PageSearch};
use crate::widgets::save_bar::{SaveBar, SaveBarEvent};

pub use pages::Page;
pub use themes::apply_theme;

/// How wide a page's rows are; the themes take more for their gallery.
const COLUMN: f32 = 640.0;
const GALLERY: f32 = 960.0;

/// Whether `page` can be opened here: "Feedback" while the instance takes
/// it.
fn listed(ctx: &egui::Context, app: &AppCtx, page: Page) -> bool {
    page != Page::Feedback || crate::screens::feedback::enabled(ctx, app) == Some(true)
}

/// Where the gear and Strg+, lead: to the call's settings during a call,
/// where the list is a page of its own to the list, else to the page this
/// account opened last on this device.
pub(crate) fn entry(ctx: &egui::Context, app: &AppCtx) -> String {
    let in_call = app.call.with_state(crate::screens::voice::session::joined);
    if in_call.is_some() {
        return Page::Media.href();
    }
    if layout::collapsed(ctx) {
        return LIST.to_owned();
    }
    let user = me(app).map(|user| user.id);
    crate::screens::shell::last_settings_area(ctx, user)
        .map(|id| pages::place(&id, "").page)
        .filter(|page| listed(ctx, app, *page))
        .unwrap_or_default()
        .href()
}

/// The list of areas, a page of its own where the sidebar is folded.
const LIST: &str = "/settings";

/// Where a way to the call's settings leads (#570). The call goes on
/// meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaTarget {
    Audio,
    Video,
    Diagnostics,
}

fn media_link_id() -> Id {
    Id::unique("gelabber-media-link")
}

/// Asks for Settings on `target`; the shell follows it this frame
/// ([`follow_media_link`]), so a popover or a dialog can ask with only the
/// context at hand.
pub fn open_media(ctx: &egui::Context, target: MediaTarget) {
    ctx.data_mut(|d| d.insert_temp(media_link_id(), Some(target)));
}

/// The way to the call's settings asked for and not yet followed.
#[cfg(test)]
pub(crate) fn pending_media(ctx: &egui::Context) -> Option<MediaTarget> {
    ctx.data(|d| d.get_temp::<Option<MediaTarget>>(media_link_id()))
        .flatten()
}

/// Goes where [`open_media`] asked, once.
pub fn follow_media_link(ctx: &egui::Context, app: &mut AppCtx) {
    let Some(target) = ctx
        .data_mut(|d| d.remove_temp::<Option<MediaTarget>>(media_link_id()))
        .flatten()
    else {
        return;
    };
    app.nav.navigate(&match target {
        MediaTarget::Audio => Page::Media.href(),
        MediaTarget::Video => search::href(Page::Media, "camera"),
        MediaTarget::Diagnostics => Page::Diagnostics.href(),
    });
    // Asked again while already there: scroll there again.
    section::again(ctx);
}

/// The open page's forms; another page or account starts them afresh.
#[derive(Default)]
pub(crate) struct PageState {
    page: Option<Page>,
    user: Option<Uuid>,
    pub security: security::SecurityState,
    pub devices: devices::State,
    pub card: card_editor::State,
    pub appearance: appearance::State,
    pub themes: themes::PanelState,
    pub media: media::State,
    pub sounds: sounds::State,
    pub shortcuts: shortcuts::State,
    pub notifications: notifications::State,
    pub privacy: privacy::State,
    pub chat: chat::State,
    pub desktop_app: desktop_app::State,
    pub about: about::State,
    pub locale: locale::State,
    pub feedback: feedback::State,
    /// A navigation that waits for a "discard?" answer.
    pub leave_to: Option<String>,
    /// Another page moves the focus to its name in the header.
    focus_heading: bool,
}

fn page_state(ctx: &egui::Context) -> Arc<Mutex<PageState>> {
    let id = Id::unique("gelabber-settings-page");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(PageState::default())))
            .clone()
    })
}

/// The signed-in account: the client's copy, else the app session's.
pub(crate) fn me(app: &AppCtx) -> Option<User> {
    app.client.with_state(|s| s.me().cloned()).or_else(|| {
        app.session
            .user()
            .and_then(|v| serde_json::from_value::<User>(v.clone()).ok())
    })
}

/// Keeps the app session in step after the client replaced the user.
pub(crate) fn adopt_user(app: &mut AppCtx, user: &User) {
    if let Ok(value) = serde_json::to_value(user) {
        app.session.adopt(&serde_json::json!({ "user": value }));
    }
}

/// The workspace data the pages read (themes, privacy, servers); loaded
/// once if the shell has not done it yet.
pub(crate) fn ensure_workspace(app: &AppCtx, ctx: &egui::Context) {
    let id = Id::unique("gelabber-settings-bootstrap");
    let asked = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let needed = app
        .client
        .with_state(|s| !s.bootstrapped && s.op("bootstrap").is_none());
    if needed && !asked {
        ctx.data_mut(|d| d.insert_temp(id, true));
        app.client.bootstrap();
    }
}

/// The result of the client operation `key` once it settled, then forgets it.
pub(crate) fn settled(app: &AppCtx, key: &str) -> Option<Result<(), gelabber_client::ApiError>> {
    let state = app.client.with_state(|s| s.op(key).cloned());
    match state {
        Some(OpState::Done) => {
            app.client.clear_op(key);
            Some(Ok(()))
        }
        Some(OpState::Failed(e)) => {
            app.client.clear_op(key);
            Some(Err(e))
        }
        _ => None,
    }
}

pub(crate) fn op_pending(app: &AppCtx, key: &str) -> bool {
    app.client
        .with_state(|s| matches!(s.op(key), Some(OpState::Pending)))
}

/// Drops what the window knows about the previous account's themes (a
/// new app after "Instanz wechseln").
pub fn forget_account(ctx: &egui::Context) {
    themes::forget(ctx);
}

/// What the settings change for the whole window: the account's theme
/// (or a gallery preview), text size and reduced motion. Cheap; the shell
/// calls it every frame so every page follows, with the `server` that is
/// open for its accent colour (GEL-232).
pub fn apply_preferences(
    ctx: &egui::Context,
    client: &gelabber_client::Client,
    server: Option<Uuid>,
) {
    themes::apply_theme(ctx, client, server);
    prefs::apply(ctx, &prefs::get(ctx));
    messages::follow(ctx, client);
}

// -------------------------------------------------------------- the list

fn groups(ctx: &egui::Context, app: &AppCtx) -> Vec<PageGroup> {
    let unread = crate::screens::feedback::unread(ctx, app) > 0;
    let link = |page: Page| {
        let mut link = PageLink::new(page.id(), page.label());
        // An answer waits on the page under it.
        if page == Page::App && unread {
            link.dot = true;
            link.note = Some(texts::area_feedback_unread().to_owned());
        }
        link
    };
    pages::GROUPS
        .iter()
        .map(|(label, pages)| PageGroup {
            label: Some(label().to_owned()),
            links: pages.iter().copied().map(link).collect(),
        })
        .collect()
}

/// The list of areas in the sidebar's column (`ui.max_rect()`).
pub fn sidebar(ui: &mut Ui, app: &mut AppCtx, area: Option<&str>) {
    let part = app.nav.location().fragment.clone();
    let page = pages::place(area.unwrap_or_default(), &part).page;
    if let Some(event) = list(ui, app, Some(page.area())) {
        follow(ui.ctx(), app, event);
    }
}

/// The list; draws into `ui.max_rect()`.
fn list(ui: &mut Ui, app: &AppCtx, current: Option<Page>) -> Option<PageNavEvent> {
    let ctx = ui.ctx().clone();
    let groups = groups(&ctx, app);
    let find = |query: &str| search::hits(&ctx, app, query);
    PageNav::new("settings", texts::title(), texts::close_label(), &groups)
        .current(current.map(Page::id))
        .search(PageSearch {
            label: texts::search_label(),
            nothing: texts::search_nothing(),
            find: &find,
        })
        .show(ui)
}

fn follow(ctx: &egui::Context, app: &mut AppCtx, event: PageNavEvent) {
    match event {
        PageNavEvent::Open(id) => go(ctx, app, &format!("{LIST}/{id}")),
        PageNavEvent::Found(href) => search::open(ctx, app, &href),
        PageNavEvent::Back => {
            let to = close::target(app.nav, "/");
            go(ctx, app, &to);
        }
    }
}

/// Navigates, asking first while the page has unsaved changes.
pub(crate) fn go(ctx: &egui::Context, app: &mut AppCtx, href: &str) {
    let shared = page_state(ctx);
    let mut s = shared.lock();
    leave(ctx, app, &mut s, href);
}

/// [`go`] for a page drawn under the state's lock, which it already holds.
/// The rail, a key or Back leave the page without asking, and its state
/// stays; elsewhere nothing would show the question.
fn leave(ctx: &egui::Context, app: &mut AppCtx, s: &mut PageState, href: &str) {
    let here = app.nav.location();
    let shown = match &here.route {
        Route::Settings(Some(id)) => Some(pages::place(id, &here.fragment).page),
        _ => None,
    };
    if shown.is_none() || shown != s.page || Route::parse(href) == here.route {
        app.nav.navigate(href);
    } else if s.page == Some(Page::Profile) && s.card.dirty() {
        s.leave_to = Some(href.to_owned());
        controls::ask(
            ctx,
            controls::Confirm::danger(
                "card-leave",
                texts::card_discard_title(),
                Some(texts::card_discard_message()),
                texts::card_discard(),
            ),
        );
    } else if s.page == Some(Page::Themes) && s.themes.draft_dirty() && !themes::shows_draft(ctx) {
        s.leave_to = Some(href.to_owned());
        controls::ask(
            ctx,
            controls::Confirm::danger(
                "theme-leave",
                gelabber_i18n::themes::draft_discard_title(),
                Some(gelabber_i18n::themes::draft_discard_message()),
                gelabber_i18n::themes::draft_discard(),
            ),
        );
    } else {
        app.nav.navigate(href);
    }
}

// ----------------------------------------------------------------- page

/// The page the address names, after an old address went on to the new
/// one; none where the list is the page.
fn named(ctx: &egui::Context, app: &mut AppCtx, area: Option<&str>) -> Option<Page> {
    let Some(id) = area else {
        if layout::collapsed(ctx) {
            return None;
        }
        let page = Page::default();
        app.nav.replace(&page.href());
        return Some(page);
    };
    let part = app.nav.location().fragment.clone();
    let mut place = pages::place(id, &part);
    if place.page == Page::Feedback && crate::screens::feedback::enabled(ctx, app) == Some(false) {
        place = pages::Place {
            page: Page::App,
            part: "",
        };
    }
    if place.page.id() != id || place.part != part {
        let mut to = app.nav.location().clone();
        to.fragment = place.part.to_owned();
        // With what the link carries, such as `?connected=google` after
        // linking a provider.
        app.nav.replace(&to.moved_to(&place.page.href()));
    }
    Some(place.page)
}

/// The page and its header, or the list; draws into `ui.max_rect()`.
pub fn page(ui: &mut Ui, app: &mut AppCtx, area: Option<&str>) {
    let ctx = ui.ctx().clone();
    ensure_workspace(app, &ctx);
    apply_preferences(&ctx, app.client, None);
    let rect = ui.max_rect();
    // Folded, the list is a level of its own.
    let levels = layout::collapsed(&ctx);
    let page = named(&ctx, app, area);
    // The editor of a theme is a view of its own over all themes.
    let editing = page == Some(Page::Themes) && page_state(&ctx).lock().themes.editing();
    let entrance = page_nav::enter(
        &ctx,
        "settings",
        if editing {
            "theme-editor"
        } else {
            page.map_or("", Page::id)
        },
        // Beside the list only a page under an area is a level deeper.
        Some(match page {
            Some(page) if levels => page.level() + u8::from(editing),
            Some(page) => page.level() - 1 + u8::from(editing),
            None => 0,
        }),
    );
    let Some(user) = me(app) else {
        controls::header(ui, rect, "", None);
        close::button(ui, rect);
        return;
    };
    let shared = page_state(&ctx);
    let mut s = shared.lock();
    let Some(page) = page else {
        s.page = None;
        drop(s);
        let mut level =
            ui.new_child(UiBuilder::new().max_rect(rect.translate(vec2(entrance.shift, 0.0))));
        level.multiply_opacity(entrance.shown);
        crate::gradient::paint_page(level.painter(), rect);
        let mut event = list(&mut level, app, None);
        if close::button(ui, rect) || close::escape(&ctx) {
            event = Some(PageNavEvent::Back);
        }
        if let Some(event) = event {
            follow(&ctx, app, event);
        }
        controls::show_confirm(&ctx);
        return;
    };
    if s.page != Some(page) || s.user != Some(user.id) {
        // A draft tried on across the app is still there afterwards.
        let kept = s.user == Some(user.id) && s.themes.draft_dirty();
        let fresh = PageState {
            themes: if kept {
                std::mem::take(&mut s.themes)
            } else {
                Default::default()
            },
            page: Some(page),
            user: Some(user.id),
            focus_heading: true,
            ..PageState::default()
        };
        *s = fresh;
        crate::screens::shell::remember_settings_area(&ctx, user.id, page.id());
    }
    for key in ["card-leave", "theme-leave"] {
        if let Some(yes) = controls::answer(&ctx, key)
            && let Some(href) = s.leave_to.take().filter(|_| yes)
        {
            // Only what the question was about: a theme's draft outlives the
            // profile's page.
            if key == "theme-leave" {
                s.themes.drop_draft();
            } else {
                s.card.discard(&ctx, &user);
            }
            app.nav.navigate(&href);
            return;
        }
    }

    let up = match page.parent() {
        Some(parent) => Some(parent.href()),
        None if levels => Some(LIST.to_owned()),
        None => None,
    };
    // Beside the list its button stands before "Zurück".
    let lead = if up.is_some() && !levels {
        page_nav::BESIDE_TOGGLE
    } else {
        0.0
    };
    let title = layout::HEADER_LEAD + 20.0 + lead;
    let name = if editing {
        gelabber_i18n::themes::editor_title()
    } else {
        page.label()
    };
    controls::header_from(ui, rect, name, None, title);
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), layout::HEADER_HEIGHT));
    let title = ui.interact(bar, Id::unique("settings-title"), egui::Sense::hover());
    crate::widgets::announce(&title, egui::Role::Heading, name);
    // The page's name takes the focus, so the next Tab is its first control.
    let take = std::mem::take(&mut s.focus_heading);
    let anchor = Id::unique("gelabber-settings-heading");
    crate::app::focus_anchor(ui, anchor, bar.left_bottom(), take);
    if let Some(up) = up
        && page_nav::back_button_from(ui, rect, lead)
    {
        if editing {
            themes::leave_editor(&ctx, &mut s.themes);
        } else {
            leave(&ctx, app, &mut s, &up);
        }
    }
    let mut closing = close::button(ui, rect);
    body(ui, app, &user, &mut s, page, entrance);
    if close::escape(&ctx) {
        // Esc leaves the editor first, then the settings.
        if s.themes.editing() && page == Page::Themes {
            themes::leave_editor(&ctx, &mut s.themes);
        } else {
            closing = true;
        }
    }
    if editing && !s.themes.editing() {
        s.focus_heading = true;
    }
    if closing {
        let to = close::target(app.nav, "/");
        leave(&ctx, app, &mut s, &to);
    }
    drop(s);
    controls::show_confirm(&ctx);
}

/// `page` under its header, over the bar that saves the profile.
fn body(
    ui: &mut Ui,
    app: &mut AppCtx,
    user: &User,
    s: &mut PageState,
    page: Page,
    entrance: page_nav::Entrance,
) {
    let ctx = ui.ctx().clone();
    let rect = ui.max_rect();
    let refusal = s.card.refusal().map(str::to_owned);
    let bar = SaveBar::new(
        ("settings", page.id()),
        page == Page::Profile && s.card.dirty(),
        s.card.saving(),
    )
    .error(refusal.as_deref());
    let room = Rect::from_min_max(
        pos2(rect.left(), rect.top() + layout::HEADER_HEIGHT),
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
    if page == Page::Themes && s.themes.editing() {
        themes::editor(&mut content, app, &mut s.themes, place, COLUMN);
        return;
    }
    let widest = if page == Page::Themes {
        GALLERY
    } else {
        COLUMN
    };
    controls::scroll(&mut content, place, page.id(), None, |ui| {
        let left = ui.cursor().min.x;
        let full = ui.available_width();
        let width = widest.min(full - 2.0 * pad).max(0.0);
        ui.add_space(space::S6);
        let inner = Rect::from_min_size(
            pos2(left + (full - width) / 2.0, ui.cursor().min.y),
            vec2(width, f32::INFINITY),
        );
        let mut col = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        col.spacing_mut().item_spacing = egui::Vec2::ZERO;
        section::follow(&col, page, &app.nav.location().fragment);
        let to = contents(&mut col, app, user, s, page);
        let bottom = col.min_rect().bottom() + space::S10;
        ui.advance_cursor_after_rect(Rect::from_min_max(
            pos2(left, inner.top()),
            pos2(left + full, bottom),
        ));
        if let Some(to) = to {
            leave(&ctx, app, s, &to);
        }
    });
    match bar.show(ui, rect) {
        Some(SaveBarEvent::Discard) => s.card.discard(&ctx, user),
        Some(SaveBarEvent::Save) => s.card.save(&ctx, app),
        None => {}
    }
}

/// What `page` holds; the address of the page a row on it leads to, once it
/// was pressed.
fn contents(
    ui: &mut Ui,
    app: &mut AppCtx,
    user: &User,
    s: &mut PageState,
    page: Page,
) -> Option<String> {
    let mut to = None;
    match page {
        Page::Profile => card_editor::page(ui, app, user, &mut s.card),
        Page::Security => to = security::area(ui, app, user, &mut s.security),
        Page::Devices => devices::page(ui, app, &mut s.devices),
        Page::Privacy => {
            privacy::area(ui, app, &mut s.privacy);
        }
        Page::Notifications => to = notifications::area(ui, app, &mut s.notifications),
        Page::Sounds => sounds::area(ui, app, &mut s.sounds),
        Page::Media => to = media::area(ui, app, &mut s.media),
        Page::Diagnostics => media::diagnostics(ui, app),
        Page::Appearance => {
            if appearance::area(ui, app, &mut s.appearance) {
                to = Some(Page::Themes.href());
            }
            controls::group_gap(ui);
            messages::group(ui, app, &mut s.appearance.messages);
            chat::rows(ui, app, user, &mut s.chat);
            appearance::advanced(ui, app);
        }
        Page::Themes => themes::area(ui, app, &mut s.themes),
        Page::Shortcuts => shortcuts::area(ui, &mut s.shortcuts),
        Page::App => to = about::page(ui, app, user, s),
        Page::Feedback => feedback::area(ui, app, &mut s.feedback),
    }
    to
}
