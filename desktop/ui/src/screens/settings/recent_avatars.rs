//! "Frühere Bilder" in the menu of the profile's picture (GEL-332): the
//! uploads it had before, newest first. A click on one makes it the picture
//! again; the button at its corner deletes it. Only their owner sees them.

use egui::{Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use gelabber_client::{RecentAvatar, User};
use gelabber_i18n::settings as texts;
use uuid::Uuid;

use super::controls;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::{Avatar, AvatarSize, IconButton};

/// What was clicked.
pub enum Pick {
    Use(Uuid),
    Remove(Uuid),
}

const PICTURE: f32 = 44.0;
const REMOVE: f32 = 20.0;
const GAP: f32 = space::S3;

/// The heading and the pictures in rows as wide as `ui`; `chosen` is marked.
pub fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    list: &[RecentAvatar],
    user: &User,
    chosen: Option<Uuid>,
) -> Option<Pick> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let left = ui.cursor().min.x + space::S2;
    controls::place(
        ui,
        egui::UiBuilder::new().max_rect(
            ui.available_rect_before_wrap()
                .translate(vec2(space::S2, 0.0)),
        ),
        |ui| {
            controls::read_paragraph(
                ui,
                "gelabber-recent-avatars",
                egui::Role::Label,
                texts::profile_recent(),
                text::META,
                c.muted,
                width,
            )
        },
    );
    ui.add_space(text::META.line_px() + space::S2);
    let cols = ((width - space::S2 + GAP) / (PICTURE + GAP))
        .floor()
        .max(1.0) as usize;
    let top = ui.cursor().min.y;
    let mut pick = None;
    for (i, avatar) in list.iter().enumerate() {
        let (col, row) = ((i % cols) as f32, (i / cols) as f32);
        let picture = Rect::from_min_size(
            pos2(left + col * (PICTURE + GAP), top + row * (PICTURE + GAP)),
            vec2(PICTURE, PICTURE),
        );
        let id = Id::unique(("gelabber-recent-avatar", avatar.file));
        let response = ui.interact(picture, id, Sense::click());
        let name = texts::profile_recent_use(i + 1);
        crate::widgets::announce(&response, egui::Role::Button, &name);
        Avatar::new(Some(user.id), &user.name)
            .image(Some(&avatar.url), app.images)
            .size(AvatarSize::Px(PICTURE as u16))
            .paint(ui, picture);
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), picture, PICTURE / 2.0, &theme);
        } else if chosen == Some(avatar.file) || response.hovered() {
            let ring = Stroke::new(2.0, c.text);
            ui.painter()
                .circle_stroke(picture.center(), PICTURE / 2.0 + 2.0, ring);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            pick = Some(Pick::Use(avatar.file));
        }
        let corner = Rect::from_min_size(
            pos2(picture.right() - REMOVE + 4.0, picture.top() - 4.0),
            vec2(REMOVE, REMOVE),
        );
        ui.painter()
            .circle_filled(corner.center(), REMOVE / 2.0, c.elevated);
        let label = texts::profile_recent_remove(i + 1);
        let remove = IconButton::new(Icon::Close, &label)
            .size(REMOVE)
            .icon_size(12.0)
            .at(corner);
        if ui.add(remove).clicked() {
            pick = Some(Pick::Remove(avatar.file));
        }
    }
    let rows = list.len().div_ceil(cols) as f32;
    let height = rows * PICTURE + (rows - 1.0).max(0.0) * GAP + space::S1;
    ui.allocate_exact_size(vec2(width, height), Sense::hover());
    pick
}
