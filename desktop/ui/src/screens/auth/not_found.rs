//! An address Gelabber does not have. Someone signed in stays in the app
//! ([`pane`]); signed out it is a card of the sign-in pages.

use egui::{Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_i18n::auth;

use super::{layout, submit};
use crate::app::AppCtx;
use crate::theme::space;

pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    layout::frame(ui, app, "not-found", |ui, app| {
        layout::focused_heading(ui, auth::not_found_title());
        ui.add_space(space::S6);
        if submit(ui, auth::page_to_sign_in(), "", false) {
            app.nav.navigate("/login");
        }
    });
}

/// In the app's page `rect`, in its middle.
pub fn pane(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    crate::gradient::paint_page(ui.painter(), rect);
    let width = (rect.width() - 2.0 * space::S6).min(318.0);
    let at = pos2(
        rect.center().x - width / 2.0,
        (rect.center().y - 60.0).max(rect.top() + space::S10 + space::S6),
    );
    let place = Rect::from_min_size(at, vec2(width, 120.0));
    let mut card = ui.new_child(UiBuilder::new().max_rect(place));
    card.spacing_mut().item_spacing.y = 0.0;
    layout::focused_heading(&mut card, auth::not_found_title());
    card.add_space(space::S6);
    if submit(&mut card, auth::not_found_home(), "", false) {
        app.nav.navigate("/");
    }
}
