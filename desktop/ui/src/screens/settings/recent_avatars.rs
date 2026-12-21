//! "Frühere Bilder" under the picture in "Profil" (GEL-332): the uploads
//! the picture had before, newest first. A click on one makes it the
//! picture again, "Entfernen" deletes it. Only their owner sees them.

use egui::{Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use gelabber_client::RecentAvatar;
use gelabber_i18n::{common, settings as texts};
use uuid::Uuid;

use super::controls;
use crate::app::AppCtx;
use crate::text;
use crate::theme::{Theme, control};
use crate::widgets::{Avatar, AvatarSize, Button};

/// What was clicked.
pub enum Pick {
    Use(Uuid),
    Remove(Uuid),
}

const CELL: f32 = 88.0;
const GAP: f32 = 8.0;
const PICTURE: f32 = 48.0;

/// The heading, one cell per picture (the picture, "Entfernen" under it)
/// and the line that only you see them. `busy`: a write runs, nothing
/// takes clicks; `choosing`: the picture being made the current one.
#[allow(clippy::too_many_arguments)]
pub fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    list: &[RecentAvatar],
    user: Uuid,
    name: &str,
    busy: bool,
    choosing: Option<Uuid>,
    width: f32,
) -> Option<Pick> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    controls::read_paragraph(
        ui,
        "gelabber-recent-avatars",
        egui::Role::Label,
        texts::profile_recent(),
        text::UI,
        c.text,
        width,
    );
    ui.add_space(8.0);
    let cols = ((width + GAP) / (CELL + GAP)).floor().max(1.0) as usize;
    let cell_h = PICTURE + 6.0 + control::SM;
    let top = ui.cursor().min;
    let mut pick = None;
    for (i, avatar) in list.iter().enumerate() {
        let (col, row) = ((i % cols) as f32, (i / cols) as f32);
        let cell = Rect::from_min_size(
            pos2(top.x + col * (CELL + GAP), top.y + row * (cell_h + GAP)),
            vec2(CELL, cell_h),
        );
        let picture = Rect::from_min_size(
            pos2(cell.center().x - PICTURE / 2.0, cell.top()),
            vec2(PICTURE, PICTURE),
        );
        let sense = if busy { Sense::hover() } else { Sense::click() };
        let response = ui.interact(
            picture,
            Id::unique(("gelabber-recent-avatar", avatar.file)),
            sense,
        );
        crate::widgets::announce(
            &response,
            egui::Role::Button,
            &texts::profile_recent_use(i + 1),
        );
        Avatar::new(Some(user), name)
            .image(Some(&avatar.url), app.images)
            .size(AvatarSize::Px(PICTURE as u16))
            .paint(ui, picture);
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), picture, PICTURE / 2.0, &theme);
        } else if choosing == Some(avatar.file) || (response.hovered() && !busy) {
            let ring = Stroke::new(2.0, c.accent);
            ui.painter()
                .circle_stroke(picture.center(), PICTURE / 2.0 + 2.0, ring);
        }
        if response.hovered() && !busy {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            pick = Some(Pick::Use(avatar.file));
        }
        let remove = Rect::from_min_size(
            pos2(cell.left(), picture.bottom() + 6.0),
            vec2(CELL, control::SM),
        );
        let label = texts::profile_recent_remove(i + 1);
        let removed = ui
            .put(
                remove,
                Button::new(common::remove())
                    .small()
                    .ghost()
                    .name(&label)
                    .width(CELL)
                    .disabled(busy),
            )
            .clicked();
        if removed && !busy {
            pick = Some(Pick::Remove(avatar.file));
        }
    }
    let rows = list.len().div_ceil(cols) as f32;
    ui.advance_cursor_after_rect(Rect::from_min_size(
        top,
        vec2(width, rows * cell_h + (rows - 1.0).max(0.0) * GAP),
    ));
    ui.add_space(6.0);
    controls::read_paragraph(
        ui,
        "gelabber-recent-avatars-hint",
        egui::Role::Label,
        texts::profile_recent_hint(),
        controls::HINT,
        c.muted,
        width,
    );
    pick
}
