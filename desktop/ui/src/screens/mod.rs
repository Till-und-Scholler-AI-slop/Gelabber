//! The screens, one per route of web/src/routes.tsx. Each keeps its form
//! state in [`ScreenState`], which resets whenever the location changes.

pub mod auth;
pub mod chat;
pub mod discover;
pub mod feedback;
pub mod layout;
pub mod layout_preview;
pub mod measure;
pub mod server_settings;
pub mod settings;
pub mod shell;
pub mod voice;
pub mod whiteboard;

use egui::Ui;

use crate::app::{AppCtx, Location};
use crate::route::Route;

/// Per-screen state for the current location.
pub enum ScreenState {
    None,
    Login(auth::login::State),
    Register(auth::register::State),
    ForgotPassword(auth::forgot_password::State),
    ResetPassword(auth::reset_password::State),
    VerifyEmail(auth::verify_email::State),
    Invite(auth::invite::State),
    Template(auth::template::State),
    SignInName(auth::sign_in_name::State),
    SignInCode(auth::sign_in_code::State),
}

impl ScreenState {
    pub fn for_location(location: &Location) -> Self {
        match &location.route {
            Route::Login => Self::Login(auth::login::State::new(
                location.query("email").unwrap_or_default(),
            )),
            Route::Register => Self::Register(auth::register::State::default()),
            Route::ForgotPassword => Self::ForgotPassword(auth::forgot_password::State::new(
                location.query("email").unwrap_or_default(),
            )),
            Route::ResetPassword => {
                Self::ResetPassword(auth::reset_password::State::new(&location.fragment))
            }
            Route::VerifyEmail => {
                Self::VerifyEmail(auth::verify_email::State::new(&location.fragment))
            }
            Route::Invite(code) => Self::Invite(auth::invite::State::new(code)),
            Route::Template(code) => Self::Template(auth::template::State::new(code)),
            Route::SignInName => {
                Self::SignInName(auth::sign_in_name::State::new(&location.fragment))
            }
            Route::SignInCode => {
                Self::SignInCode(auth::sign_in_code::State::new(&location.fragment))
            }
            _ => Self::None,
        }
    }
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, state: &mut ScreenState) {
    // Outside the workspace a call goes on, and its bar with it, across the
    // window's bottom as AppShell's `VoiceSessionControls` (`left: 0`); the
    // page keeps its height free below its end (`#app-content`'s
    // `padding-bottom: var(--lr-media-space)`). The shell draws its own.
    // Only for someone signed in, as the web mounts it (`{user ? … : null}`):
    // a lost call's bar would offer a rejoin from the sign-in page.
    let screen = ui.ctx().content_rect();
    let signed_in = app.client.with_state(|s| s.me().is_some());
    let space = if signed_in {
        shell::bar_height(ui, app, screen, screen.left())
    } else {
        0.0
    };
    set_media_space(ui.ctx(), space);
    if page(ui, app, state) && signed_in {
        shell::call_bar(ui, app, screen, screen.left(), screen.left());
    }
}

/// Draws the location's page; whether it lies outside the shell.
fn page(ui: &mut Ui, app: &mut AppCtx, state: &mut ScreenState) -> bool {
    match state {
        ScreenState::Login(s) => auth::login::show(ui, app, s),
        ScreenState::Register(s) => auth::register::show(ui, app, s),
        ScreenState::ForgotPassword(s) => auth::forgot_password::show(ui, app, s),
        ScreenState::ResetPassword(s) => auth::reset_password::show(ui, app, s),
        ScreenState::VerifyEmail(s) => auth::verify_email::show(ui, app, s),
        ScreenState::Invite(s) => auth::invite::show(ui, app, s),
        ScreenState::Template(s) => auth::template::show(ui, app, s),
        ScreenState::SignInName(s) => auth::sign_in_name::show(ui, app, s),
        ScreenState::SignInCode(s) => auth::sign_in_code::show(ui, app, s),
        ScreenState::None => {
            if let Route::Operator(page) = app.nav.route().clone()
                && !missing(ui.ctx(), app)
            {
                shell::operator::hand_off(ui.ctx(), app, page.as_deref());
            }
            if missing(ui.ctx(), app) && app.client.with_state(|s| s.me().is_none()) {
                auth::not_found::show(ui, app);
            } else {
                shell::show(ui, app);
                return false;
            }
        }
    }
    true
}

/// Whether the address leads nowhere, for this account.
pub(crate) fn missing(ctx: &egui::Context, app: &AppCtx) -> bool {
    match app.nav.route() {
        Route::NotFound(_) => true,
        // Only for an operator, and only the pages the area has: everyone
        // else meets "not found", as on the web (`requireOperator`).
        Route::Operator(page) => {
            !app.session.operator() || !shell::operator::is_page(page.as_deref())
        }
        // Off, the directory has no page (the web's `notFound()`).
        Route::Discover(_) => discover::guard(ctx, app) == Some(false),
        _ => false,
    }
}

fn media_space_id() -> egui::Id {
    egui::Id::unique("gelabber-media-space")
}

fn set_media_space(ctx: &egui::Context, space: f32) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(media_space_id(), (space, frame)));
}

/// The call bar's height on this frame's page outside the workspace
/// (`--lr-media-space`), 0 without one: the page's end scrolls that much
/// further, clear of the bar.
pub fn media_space(ctx: &egui::Context) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<(f32, u64)>(media_space_id()))
        .filter(|(_, f)| *f == frame)
        .map_or(0.0, |(space, _)| space)
}
