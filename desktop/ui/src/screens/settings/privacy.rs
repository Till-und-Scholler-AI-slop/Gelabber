//! "Datenschutz" (GEL-161): the domains whose links open without the
//! question before another site.

use egui::Ui;
use gelabber_i18n::{common, settings as texts};

use super::controls::{self, RowButton};
use super::prefs;
use crate::text;
use crate::theme::Theme;

pub fn area(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let c = Theme::of(&ctx).c;
    controls::group_legend(ui, texts::privacy_trusted_title(), None);
    controls::hint(ui, texts::privacy_trusted_hint());
    ui.add_space(12.0);
    let trusted = prefs::get(&ctx).trusted_domains;
    if trusted.is_empty() {
        let empty = texts::privacy_trusted_empty();
        let shown = text::label(ui, empty, text::BODY.line_height(1.6), c.muted);
        crate::widgets::announce(&shown, egui::Role::Label, empty);
        return;
    }
    for domain in &trusted {
        if controls::action_row(ui, domain, "", None, Some(RowButton::new(common::remove()))) {
            prefs::update(&ctx, |p| p.trusted_domains.retain(|d| d != domain));
        }
    }
}
