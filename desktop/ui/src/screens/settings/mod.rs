//! User settings (web pages/UserSettingsPage.tsx, settingsAreas.ts,
//! SettingsAreaContent.tsx, settings.css): the area navigation in the
//! sidebar column and one area per page.

pub mod about;
pub mod advanced;
mod animated_avatar;
pub mod appearance;
pub mod badges;
pub(crate) mod bio;
pub mod card;
pub mod card_style;
mod chat;
pub(crate) mod close;
pub(crate) mod color_field;
pub mod controls;
pub mod desktop_app;
mod device_approval;
mod email;
pub mod feedback;
pub mod media;
pub mod messages;
pub mod notifications;
mod passkeys;
pub mod prefs;
pub mod privacy;
pub mod profile;
mod recent_avatars;
pub(crate) mod search;
mod section;
pub mod security;
mod server_tag;
pub mod shortcuts;
pub mod sign_in;
#[cfg(test)]
mod tests_drawn;
pub mod text_size;
pub mod themes;
mod two_factor;

use std::sync::Arc;

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{OpState, User};
use gelabber_i18n::{Text, settings as texts, settings_search as keywords};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::route::Route;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{eased, focus_ring_inset, keyboard_focus};
use controls::Scope;

pub use section::Section;
pub use themes::apply_theme;

/// `SETTINGS_AREAS`: id, group, label, keywords, description, scope tag.
pub struct Area {
    pub id: &'static str,
    pub group: &'static str,
    pub label: Text,
    /// What else finds it in the quick switcher.
    keywords: Text,
    pub description: Text,
    pub scope: Option<Scope>,
}

pub const AREAS: [Area; 15] = [
    Area {
        id: "profile",
        group: "account",
        label: texts::area_profile_label,
        keywords: keywords::profile,
        description: texts::area_profile_description,
        scope: Some(Scope::Account),
    },
    Area {
        id: "security",
        group: "account",
        label: texts::area_security_label,
        keywords: keywords::security,
        description: texts::area_security_description,
        scope: Some(Scope::Account),
    },
    // While the instance takes feedback (#542).
    Area {
        id: "feedback",
        group: "account",
        label: texts::area_feedback_label,
        keywords: keywords::feedback,
        description: texts::area_feedback_description,
        scope: Some(Scope::Account),
    },
    Area {
        id: "blocked",
        group: "account",
        label: texts::area_blocked_label,
        keywords: keywords::blocked,
        description: texts::area_blocked_description,
        scope: Some(Scope::Account),
    },
    Area {
        id: "appearance",
        group: "app",
        label: texts::area_appearance_label,
        keywords: keywords::appearance,
        description: texts::area_appearance_description,
        scope: None,
    },
    Area {
        id: "chat",
        group: "app",
        label: texts::area_chat_label,
        keywords: keywords::chat,
        description: texts::area_chat_description,
        scope: None,
    },
    Area {
        id: "themes",
        group: "app",
        label: texts::area_themes_label,
        keywords: keywords::themes,
        description: texts::area_themes_description,
        scope: Some(Scope::Account),
    },
    Area {
        id: "audio",
        group: "app",
        label: texts::area_audio_label,
        keywords: keywords::audio,
        description: texts::area_audio_description,
        scope: Some(Scope::Device),
    },
    Area {
        id: "video",
        group: "app",
        label: texts::area_video_label,
        keywords: keywords::video,
        description: texts::area_video_description,
        scope: Some(Scope::Device),
    },
    // The call's keys (GEL-256), on this device.
    Area {
        id: "shortcuts",
        group: "app",
        label: texts::area_shortcuts_label,
        keywords: keywords::shortcuts,
        description: texts::area_shortcuts_description,
        scope: Some(Scope::Device),
    },
    Area {
        id: "notifications",
        group: "app",
        label: texts::area_notifications_label,
        keywords: keywords::notifications,
        description: texts::area_notifications_description,
        scope: None,
    },
    Area {
        id: "privacy",
        group: "app",
        label: texts::area_privacy_label,
        keywords: keywords::privacy,
        description: texts::area_privacy_description,
        // Requests in the account (GEL-320), trusted domains on the device.
        scope: None,
    },
    Area {
        id: "advanced",
        group: "app",
        label: texts::area_advanced_label,
        keywords: keywords::advanced,
        description: texts::area_advanced_description,
        scope: Some(Scope::Account),
    },
    Area {
        id: "app",
        group: "app",
        label: texts::area_app_label,
        keywords: keywords::app,
        // The web's "Gelabber als App installieren." is for the browser.
        description: texts::area_app_description_desktop,
        scope: None,
    },
    Area {
        id: "about",
        group: "app",
        label: texts::area_about_label,
        keywords: keywords::about,
        description: texts::area_about_description,
        scope: None,
    },
];

const GROUPS: [(&str, Text); 2] = [("account", texts::group_account), ("app", texts::group_app)];

/// Where `/settings` leads, and the gear the first time.
pub const DEFAULT_AREA: &str = "appearance";

/// Whether the navigation lists `area` (`visibleSettingsAreas`): "App" while
/// it holds the desktop app's updates and window, "Feedback" while the
/// instance takes it.
fn listed(ctx: &egui::Context, app: &AppCtx, area: &str) -> bool {
    match area {
        "app" => desktop_app::has_content(ctx),
        "feedback" => crate::screens::feedback::enabled(ctx, app) == Some(true),
        _ => true,
    }
}

/// Where the gear and Strg+, lead (`entrySettingsArea`): Audio during a
/// call, else the area this account opened last on this device.
pub(crate) fn entry(ctx: &egui::Context, app: &AppCtx) -> String {
    let user = me(app).map(|user| user.id);
    let last = crate::screens::shell::last_settings_area(ctx, user);
    let in_call = app.call.with_state(crate::screens::voice::session::joined);
    let area = if in_call.is_some() {
        "audio"
    } else {
        AREAS
            .iter()
            .map(|area| area.id)
            .find(|id| last.as_deref() == Some(*id) && listed(ctx, app, id))
            .unwrap_or(DEFAULT_AREA)
    };
    format!("/settings/{area}")
}

/// Where a way to the call's settings leads (#570, voice/mediaSettingsLink.ts):
/// Settings → Audio or Video, the diagnostics a section at the end of
/// Audio. The call goes on meanwhile.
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
        MediaTarget::Video => "/settings/video".to_owned(),
        MediaTarget::Audio => "/settings/audio".to_owned(),
        MediaTarget::Diagnostics => Section::Diagnostics.href(),
    });
    // Asked again while already there: scroll there again.
    section::again(ctx);
}

/// Old area ids that still reach their page (`settingsAreaAlias`). The
/// areas had German ids until GEL-257, and mails already sent link to
/// them, so these stay. "Profilkarte" became part of "Profil" in v0.15
/// (GEL-101).
const AREA_ALIASES: [(&str, &str); 6] = [
    ("profil", "profile"),
    ("profilkarte", "profile"),
    ("konto", "security"),
    ("blockiert", "blocked"),
    ("darstellung", "appearance"),
    ("benachrichtigungen", "notifications"),
];

fn area_of(id: Option<&str>) -> &'static Area {
    let id = id.unwrap_or(DEFAULT_AREA);
    let id = AREA_ALIASES
        .iter()
        .find(|(old, _)| *old == id)
        .map_or(id, |(_, new)| new);
    AREAS
        .iter()
        .find(|a| a.id == id)
        .or_else(|| AREAS.iter().find(|a| a.id == DEFAULT_AREA))
        .expect("default area exists")
}

/// The open area's forms; a new area or account starts them afresh, like
/// the web's remount per route.
#[derive(Default)]
pub(crate) struct PageState {
    area: &'static str,
    user: Option<Uuid>,
    pub security: security::SecurityState,
    pub card: card::CardState,
    pub server_tag: server_tag::State,
    pub appearance: appearance::State,
    pub themes: themes::PanelState,
    pub media: media::State,
    pub shortcuts: shortcuts::State,
    pub notifications: notifications::State,
    pub privacy: privacy::State,
    pub chat: chat::State,
    pub advanced: advanced::State,
    pub desktop_app: desktop_app::State,
    pub about: about::State,
    pub feedback: feedback::State,
    /// A navigation that waits for a "discard?" answer.
    pub leave_to: Option<String>,
    /// A new area moves focus to its heading (UserSettingsPage).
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

/// What the settings change for the whole window: the account's theme
/// (or a gallery preview), text size and reduced motion. Cheap; the shell
/// calls it every frame so every page follows, with the `server` that is
/// open for its accent colour (GEL-232).
/// Drops what the window knows about the previous account's themes (a
/// new app after "Instanz wechseln").
pub fn forget_account(ctx: &egui::Context) {
    themes::forget(ctx);
}

pub fn apply_preferences(
    ctx: &egui::Context,
    client: &gelabber_client::Client,
    server: Option<Uuid>,
) {
    themes::apply_theme(ctx, client, server);
    prefs::apply(ctx, &prefs::get(ctx));
    messages::follow(ctx, client);
}

// -------------------------------------------------------------- sidebar

/// `.sidebar-brand`: 700 16px, letter-spacing −0.3px.
const BRAND: TextStyle = TextStyle::new(16.0, 700.0, 1.5).tracking(-0.3 / 16.0);

/// The settings navigation in the sidebar column (`ui.max_rect()`): the
/// brand line and the Konto/App groups, above the shell's user panel.
pub fn sidebar(ui: &mut Ui, app: &mut AppCtx, area: Option<&str>) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let column = ui.max_rect();
    let current = area_of(area).id;
    // The column's panel fill (the shell's border at its right edge stays).
    let fill = Rect::from_min_max(
        column.min,
        pos2(column.right() - 1.0, column.bottom() - 56.0),
    );
    ui.painter().rect_filled(fill, 0.0, c.panel);
    let painter = ui.painter();
    crate::widgets::rule_h(
        painter,
        c.border,
        column.left()..=column.right() - 1.0,
        column.top() + 51.0,
    );
    controls::paint(
        ui,
        pos2(column.left() + 16.0, column.top() + 13.5),
        texts::title(),
        BRAND,
        c.text,
    );
    let mut y = column.top() + 52.0 + 4.0;
    let x = column.left() + 8.0;
    let width = column.width() - 1.0 - 16.0;
    for (gi, (group, label)) in GROUPS.iter().enumerate() {
        if gi > 0 {
            y += 8.0;
        }
        let caps = label().to_uppercase();
        controls::paint(
            ui,
            pos2(x + 10.0, y + 34.0 - 7.0 - text::CAPS.line_px()),
            &caps,
            text::CAPS,
            c.muted,
        );
        y += 34.0;
        let shown: Vec<&Area> = AREAS
            .iter()
            .filter(|a| a.group == *group)
            .filter(|a| listed(ui.ctx(), app, a.id) || (a.id == "app" && current == "app"))
            .collect();
        for a in shown {
            let rect = Rect::from_min_size(pos2(x, y), vec2(width, 34.0));
            let id = Id::unique(("gelabber-settings-nav", a.id));
            let response = ui.interact(rect, id, Sense::click());
            let dot = a.id == "feedback" && crate::screens::feedback::unread(ui.ctx(), app) > 0;
            response.widget_info(|| {
                let label = if dot {
                    format!("{}, {}", (a.label)(), texts::area_feedback_unread())
                } else {
                    (a.label)().to_owned()
                };
                egui::WidgetInfo::labeled(egui::Role::Link, true, label)
            });
            let on = a.id == current;
            let hover = eased(
                ui.ctx(),
                id.with("hover"),
                response.hovered(),
                Color32::TRANSPARENT,
                c.hover,
            );
            let fill = if on { c.selected } else { hover };
            let painter = ui.painter();
            painter.rect_filled(rect, corner(theme.radius.md), fill);
            if on {
                let bar = Rect::from_min_max(
                    pos2(rect.left(), rect.top() + 7.0),
                    pos2(rect.left() + 3.0, rect.bottom() - 7.0),
                );
                painter.rect_filled(
                    bar,
                    egui::CornerRadius {
                        nw: 0,
                        sw: 0,
                        ne: 3,
                        se: 3,
                    },
                    c.accent,
                );
            }
            if response.has_focus() && keyboard_focus(ui.ctx()) {
                focus_ring_inset(painter, rect, theme.radius.md, &theme);
            }
            let style = if on {
                text::BODY.weight(600.0)
            } else {
                text::BODY
            };
            let color = if on || response.hovered() {
                c.text
            } else {
                c.muted
            };
            Block::single(ui, (a.label)(), style, color)
                .paint(painter, pos2(rect.left() + 10.0, rect.top() + 6.5));
            if dot {
                crate::screens::feedback::dialog::dot(
                    painter,
                    pos2(rect.right() - 10.0 - 4.0, rect.center().y),
                    c.accent,
                );
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() && !on {
                go(ui.ctx(), app, &format!("/settings/{}", a.id));
            }
            y += 34.0;
        }
    }
}

/// Navigates, asking first while the profile has unsaved changes
/// (`useBlocker` in ProfileForm.tsx).
pub(crate) fn go(ctx: &egui::Context, app: &mut AppCtx, href: &str) {
    let shared = page_state(ctx);
    let mut s = shared.lock();
    leave(ctx, app, &mut s, href);
}

/// [`go`] for an area drawn under the page's lock, which it already holds.
/// The rail, a key or Back leave the page without asking, and its state
/// stays; elsewhere nothing would show the question.
fn leave(ctx: &egui::Context, app: &mut AppCtx, s: &mut PageState, href: &str) {
    let here = app.nav.route();
    let shown = matches!(here, Route::Settings(area) if area_of(area.as_deref()).id == s.area);
    if !shown || Route::parse(href) == *here {
        app.nav.navigate(href);
    } else if s.area == "profile" && s.card.dirty {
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
    } else if s.area == "themes" && s.themes.draft_dirty() && !themes::shows_draft(ctx) {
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

/// The settings page: header and the area, drawn into `ui.max_rect()`.
pub fn page(ui: &mut Ui, app: &mut AppCtx, area: Option<&str>) {
    let ctx = ui.ctx().clone();
    ensure_workspace(app, &ctx);
    apply_preferences(&ctx, app.client, None);
    let mut info = area_of(area);
    // "Feedback" only while the instance takes it; until the status is
    // known the page waits, as the web's route guard does.
    if info.id == "feedback" {
        match crate::screens::feedback::enabled(&ctx, app) {
            Some(true) => {}
            Some(false) => info = area_of(None),
            None => {
                controls::header(ui, ui.max_rect(), "", None);
                return;
            }
        }
    }
    // `/settings` goes on to the default area (`<Navigate replace>`), an
    // old id to its area with what the link carries, such as
    // `?connected=google` after linking a provider.
    if area.is_none_or(|a| a != info.id) {
        let href = app
            .nav
            .location()
            .moved_to(&format!("/settings/{}", info.id));
        app.nav.replace(&href);
    }
    let rect = ui.max_rect();
    // The sidebar's title already names the page (UserSettingsPage).
    controls::header(ui, rect, "", None);
    let mut closing = close::button(ui, rect);
    let Some(user) = me(app) else { return };

    let shared = page_state(&ctx);
    let mut s = shared.lock();
    if s.area != info.id || s.user != Some(user.id) {
        // A draft tried on across the app is still there afterwards.
        let kept = s.user == Some(user.id) && s.themes.draft_dirty();
        let fresh = PageState {
            themes: if kept {
                std::mem::take(&mut s.themes)
            } else {
                Default::default()
            },
            area: info.id,
            user: Some(user.id),
            focus_heading: true,
            ..PageState::default()
        };
        *s = fresh;
        crate::screens::shell::remember_settings_area(&ctx, user.id, info.id);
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
                s.card.dirty = false;
            }
            app.nav.navigate(&href);
            return;
        }
    }

    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 52.0), rect.max);
    let st = &mut *s;
    controls::scroll(ui, body, info.id, None, |ui| {
        let viewport = ui.clip_rect();
        let width = ui.available_width().min(1040.0);
        let left = ui.cursor().min.x;
        ui.add_space(32.0);
        // Rows and forms keep one measure; Profil and Themes give the
        // rest to their previews (`.settings-area > *`).
        let column = match info.id {
            "profile" | "themes" => width - 80.0,
            _ => (width - 80.0).min(controls::MEASURE),
        };
        let inner = Rect::from_min_size(
            pos2(left + 40.0, ui.cursor().min.y),
            vec2(column, f32::INFINITY),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        // The heading takes the focus, so screen readers say where they are
        // and the next Tab is the area's first control.
        let take = std::mem::take(&mut st.focus_heading);
        let heading = Id::unique("gelabber-settings-heading");
        crate::app::focus_anchor(&child, heading, child.cursor().min, take);
        let description = match info.id {
            "app" => desktop_app::description(child.ctx()),
            _ => (info.description)(),
        };
        controls::area_heading(&mut child, (info.label)(), info.scope, description);
        section::follow(&child, info.id, &app.nav.location().fragment);
        match info.id {
            "profile" => {
                card::area(&mut child, app, &user, &mut st.card, viewport);
                controls::column(&mut child, controls::MEASURE, |ui| {
                    server_tag::group(ui, app, &mut st.server_tag);
                });
                child.add_space(16.0);
                badges::overview(&mut child);
            }
            "security" => security::area(&mut child, app, &user, &mut st.security),
            "blocked" => crate::screens::shell::blocks::area(&mut child, app),
            "appearance" => appearance::area(&mut child, app, &mut st.appearance),
            "chat" => chat::area(&mut child, app, &user, &mut st.chat),
            "themes" => themes::area(&mut child, app, &mut st.themes, viewport),
            "audio" => {
                media::audio(&mut child, app, &mut st.media);
                media::diagnostics(&mut child, app);
            }
            "video" => media::video(&mut child, app, &mut st.media),
            "shortcuts" => shortcuts::area(&mut child, &mut st.shortcuts),
            "notifications" => notifications::area(&mut child, app, &mut st.notifications),
            "privacy" => privacy::area(&mut child, app, &mut st.privacy),
            "advanced" => advanced::area(&mut child, &user, &mut st.advanced),
            "app" => desktop_app::area(&mut child, &mut st.desktop_app),
            "about" => about::area(&mut child, app, &mut st.about),
            "feedback" => feedback::area(&mut child, app, &mut st.feedback),
            _ => {}
        }
        let used = child.min_rect();
        ui.advance_cursor_after_rect(Rect::from_min_max(
            pos2(left, inner.top()),
            pos2(left + width, used.bottom() + 48.0),
        ));
    });
    // An area's link: the page's state is locked here, so not through `go`.
    if let Some(href) = s.appearance.navigate.take() {
        leave(&ctx, app, &mut s, href);
    }
    closing |= close::escape(&ctx);
    if closing {
        let to = close::target(app.nav, "/");
        leave(&ctx, app, &mut s, &to);
    }
    drop(s);
    controls::show_confirm(&ctx);
}
