//! The server no longer supports this app's version (`426
//! update_required`, the server's `client_version.rs`): one notice in place
//! of the pages, with the download link, instead of an error per action.
//! The web client has no counterpart; it always comes from its own server.

use egui::Ui;
use gelabber_i18n::app;

use super::layout;
use crate::app::AppCtx;
use crate::platform::update;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::Button;

pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    layout::frame(ui, app, "update-required", |ui, _app| {
        let theme = Theme::of(ui.ctx());
        layout::heading(ui, app::update_required_title());
        layout::lead(ui, app::update_required_lead());
        ui.add_space(space::S3);
        let installed = app::update_line_installed(env!("CARGO_PKG_VERSION"));
        let block = Block::single(ui, &installed, text::UI, theme.c.muted);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), block.height().max(20.0)),
            egui::Sense::hover(),
        );
        block.paint(ui.painter(), rect.min);
        ui.add_space(space::S6);
        let download = Button::new(app::update_download())
            .primary()
            .large()
            .fill()
            .external();
        let download = ui.add(download);
        if download.clicked() {
            crate::platform::open_link(ui.ctx(), &update::latest_release_page());
        }
    });
}
