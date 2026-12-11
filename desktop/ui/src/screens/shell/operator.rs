//! `/operator` in the app (#517): the operator area is the web's only, so
//! the page is a card that opens it in the system browser, and the user
//! menu's "Betrieb" opens it there directly.

use egui::{Rect, Ui, pos2};
use gelabber_i18n::operator as texts;

use crate::app::AppCtx;
use crate::route::OLD_OPERATOR_PAGES;
use crate::screens::auth::layout;
use crate::theme::space;
use crate::widgets::Button;

/// Where `/operator` and the user menu's "Betrieb" lead
/// (`DEFAULT_OPERATOR_PAGE` in web/src/operator/areas.ts).
pub const DEFAULT_PAGE: &str = "servers";

/// The area's pages (`OPERATOR_PAGES` in web/src/operator/areas.ts).
pub const PAGES: [&str; 6] = [
    "invites", "accounts", "servers", "reports", "feedback", "usage",
];

/// `isOperatorPage`: `/operator` itself, or one of [`PAGES`]; any other
/// page is "not found", as on the web.
pub fn is_page(page: Option<&str>) -> bool {
    page.is_none_or(|page| PAGES.contains(&page))
}

/// The web client's address of `page` (the default page for `None`) that
/// the browser opens: the old `/betrieb/<page>`, the only one a server one
/// minor version older knows, and which a newer one forwards. remove in
/// v0.18: then every server knows `/operator/<page>`.
pub fn web_path(page: Option<&str>) -> String {
    let page = page.unwrap_or(DEFAULT_PAGE);
    let old = OLD_OPERATOR_PAGES
        .iter()
        .find(|(_, new)| *new == page)
        .map_or(page, |(old, _)| old);
    format!("/betrieb/{old}")
}

/// Opens `path` of the server's web client (e.g. [`web_path`]) in the
/// system browser ([`crate::platform::open_link`]).
pub fn open_in_browser(ctx: &egui::Context, app: &AppCtx, path: &str) {
    crate::platform::open_link(ctx, &app.client.http().url(path));
}

/// The hand-off card in the page column: `.lr-auth-card mx-auto my-10
/// w-full max-w-sm`, its heading and a full-width button in
/// `.auth-actions`.
pub fn show(ui: &mut Ui, app: &mut AppCtx, page: Rect, path: &str) {
    let width = page.width().min(384.0);
    let min = pos2(page.center().x - width / 2.0, page.top() + space::S10);
    layout::card_at(ui, app, min, width, |ui, app| {
        layout::heading(ui, texts::handoff_title());
        ui.add_space(space::S6);
        if ui
            .add(
                Button::new(texts::handoff_open())
                    .primary()
                    .fill()
                    .external(),
            )
            .clicked()
        {
            open_in_browser(ui.ctx(), app, path);
        }
    });
}

#[cfg(test)]
mod tests {
    /// `/operator` and its six pages have the hand-off card; any other
    /// page is "not found", as `requireOperator` answers on the web.
    #[test]
    fn only_the_areas_pages_are_known() {
        assert_eq!(
            super::PAGES,
            [
                "invites", "accounts", "servers", "reports", "feedback", "usage"
            ]
        );
        assert!(super::is_page(None));
        // The operator mail's link (#542).
        assert!(super::is_page(Some("feedback")));
        for page in super::PAGES {
            assert!(super::is_page(Some(page)), "{page}");
        }
        for page in [
            "unbekannt",
            "Servers",
            "settings",
            "",
            "server",
            "meldungen",
        ] {
            assert!(!super::is_page(Some(page)), "{page}");
        }
    }

    /// The browser gets the old address of every page, which servers one
    /// minor version older still serve and newer ones forward.
    #[test]
    fn the_browser_opens_the_old_address() {
        assert_eq!(super::web_path(None), "/betrieb/server");
        for (page, old) in [
            ("invites", "/betrieb/einladungen"),
            ("accounts", "/betrieb/konten"),
            ("servers", "/betrieb/server"),
            ("reports", "/betrieb/meldungen"),
            ("feedback", "/betrieb/feedback"),
            ("usage", "/betrieb/auslastung"),
        ] {
            assert_eq!(super::web_path(Some(page)), old, "{page}");
        }
    }
}
