//! The one way to save a page of settings: "Nicht gespeichert", "Verwerfen"
//! and "Speichern" in a bar that rises from the page's foot while a text on
//! it differs from what is saved. Switches and choices apply at once and
//! need no bar.

use egui::{Id, Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_i18n::common;

use super::motion::presence_in;
use super::{Button, hairline_h};
use crate::text;
use crate::theme::{Theme, control, motion, space};

/// The bar's full height.
const HEIGHT: f32 = control::MD + 2.0 * space::S3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveBarEvent {
    Save,
    Discard,
}

#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct SaveBar<'a> {
    id: Id,
    /// Whether the page holds something unsaved.
    dirty: bool,
    saving: bool,
    error: Option<&'a str>,
}

impl<'a> SaveBar<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, dirty: bool, saving: bool) -> Self {
        Self {
            id: Id::unique(("gelabber-save-bar", id)),
            dirty,
            saving,
            error: None,
        }
    }

    /// Why the last save was refused, where no field says it.
    pub fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    /// How much of the page's foot the bar takes in this frame: the page's
    /// content ends above it.
    pub fn height(&self, ctx: &egui::Context) -> f32 {
        HEIGHT * presence_in(ctx, self.id, self.dirty, motion::PANEL, motion::PANEL_EXIT)
    }

    /// Draws the bar at the foot of `page`.
    pub fn show(self, ui: &mut Ui, page: Rect) -> Option<SaveBarEvent> {
        let shown = self.height(ui.ctx());
        if shown <= 0.0 {
            return None;
        }
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let place = Rect::from_min_max(pos2(page.left(), page.bottom() - shown), page.max);
        let bar = Rect::from_min_size(place.min, vec2(page.width(), HEIGHT));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.shrink2(vec2(space::S4, space::S3)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        child.set_clip_rect(place.intersect(ui.clip_rect()));
        if !self.dirty {
            child.disable();
        }
        child.painter().rect_filled(bar, 0.0, c.elevated);
        hairline_h(child.painter(), &theme, bar.x_range(), bar.top());
        child.spacing_mut().item_spacing.x = space::S2;
        let mut event = None;
        let save = Button::new(common::save())
            .primary()
            .pending(self.saving.then_some(common::save()));
        if child.add(save).clicked() && !self.saving {
            event = Some(SaveBarEvent::Save);
        }
        let discard = Button::new(common::discard()).ghost().disabled(self.saving);
        if child.add(discard).clicked() {
            event = Some(SaveBarEvent::Discard);
        }
        let (note, color) = match self.error {
            Some(error) => (error, c.danger),
            None => (common::unsaved(), c.muted),
        };
        let room = (child.available_width() - space::S2).max(0.0);
        let block = crate::screens::shell::common::line(&child, note, text::UI, color, room);
        let at = pos2(
            bar.left() + space::S4,
            bar.center().y - block.height() / 2.0,
        );
        block.paint(child.painter(), at);
        let said = child.interact(
            Rect::from_min_size(at, block.size()),
            self.id.with("note"),
            egui::Sense::hover(),
        );
        let role = if self.error.is_some() {
            egui::Role::Alert
        } else {
            egui::Role::Status
        };
        super::announce(&said, role, note);
        event
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;

    use super::*;
    use crate::screens::settings::prefs::{self, Motion};

    /// The page's foot gives way as the bar rises, and comes back.
    #[test]
    fn the_bar_rises_and_goes() {
        for motion in [Motion::Full, Motion::Reduce] {
            let mut h = Harness::builder()
                .with_size(vec2(480.0, 300.0))
                .with_step_dt(1.0 / 60.0)
                .with_context_setup(move |ctx| {
                    crate::fonts::install(ctx);
                    crate::theme::set(ctx, Theme::dark());
                    prefs::update(ctx, |p| p.motion = motion);
                })
                .build_ui_state(
                    |ui, (dirty, height): &mut (bool, f32)| {
                        let bar = SaveBar::new("test", *dirty, false);
                        *height = bar.height(ui.ctx());
                        let _ = bar.show(ui, ui.max_rect());
                    },
                    (false, 0.0),
                );
            h.run_steps(3);
            assert_eq!(h.state().1, 0.0);
            for (dirty, end) in [(true, HEIGHT), (false, 0.0)] {
                h.state_mut().0 = dirty;
                h.run_steps(4);
                let height = h.state().1;
                match motion {
                    Motion::Reduce => assert_eq!(height, end),
                    _ => assert!(height > 0.0 && height < HEIGHT, "{dirty}: {height}"),
                }
                h.run_steps(20);
                assert_eq!(h.state().1, end);
            }
        }
    }
}
