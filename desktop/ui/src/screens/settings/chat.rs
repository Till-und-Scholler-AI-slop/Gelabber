//! "Chat" (GEL-344; pages/ChatSettings.tsx): what happens to a message
//! being written.

use egui::Ui;
use gelabber_i18n::settings as texts;

use super::{controls, prefs};

pub fn area(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    controls::group_legend(ui, texts::chat_writing(), None);
    let mut emoticons = prefs::get(&ctx).emoticons;
    controls::switch_row(
        ui,
        "emoticons",
        texts::chat_emoticons(),
        Some(texts::chat_emoticons_hint()),
        &mut emoticons,
        false,
    );
    prefs::update(&ctx, |p| p.emoticons = emoticons);
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable as _;

    use super::*;

    /// Off until switched on, and kept on this device.
    #[test]
    fn the_emoticon_switch_is_off_until_switched_on() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(600.0, 300.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                area(ui);
            });
        harness.run_steps(2);
        assert!(!prefs::get(&harness.ctx).emoticons);
        // The row and its knob are both the switch.
        let mut switches = harness.query_all_by_label(texts::chat_emoticons());
        switches.next().expect("switch").click();
        drop(switches);
        harness.run_steps(2);
        assert!(prefs::get(&harness.ctx).emoticons);
    }
}
