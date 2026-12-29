//! The server's picture and its banner (GEL-130) under Allgemein: both
//! apply at once, through the crop dialog.

use egui::{Color32, Id, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{Server, ServerDetail};
use gelabber_i18n::{common, server_settings as texts};

use super::Load;
use super::directory::label;
use crate::app::AppCtx;
use crate::images::ImageState;
use crate::initials::{tile_initials, tile_tone};
use crate::rules::{Failure, failure_message};
use crate::screens::settings::controls::{self, ImageEvent, ImageFlow, Status};
use crate::task::{Pending, poll};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::crop::CropTarget;
use crate::widgets::{Button, InlineStatus};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Icon,
    Banner,
}

/// One of the two while it changes.
#[derive(Default)]
pub(super) struct Picture {
    status: Status,
    load: Load<Server>,
    removing: bool,
    /// The picked file on its way through the crop dialog.
    pub(super) image: Option<ImageFlow>,
}

impl Picture {
    pub(super) fn poll(&mut self, ui: &Ui, app: &AppCtx) {
        match poll(&mut self.load) {
            None => {}
            Some(Ok(server)) => {
                self.status.success(ui, common::saved());
                app.client.server_saved(server);
            }
            Some(Err(e)) => self.status.error(
                ui,
                failure_message(&Failure::from_api(&e), chrono::Utc::now()),
            ),
        }
    }

    /// The upload, "Entfernen" once there is one, and how it went.
    pub(super) fn actions(&mut self, ui: &mut Ui, app: &AppCtx, detail: &ServerDetail, part: Part) {
        let id = detail.server.id;
        let (upload, pick, target, url) = match part {
            Part::Icon => (
                texts::icon_upload(),
                texts::icon_pick_label(),
                CropTarget::SERVER_IMAGE,
                &detail.server.icon_url,
            ),
            Part::Banner => (
                texts::banner_upload(),
                texts::banner_pick_label(),
                CropTarget::BANNER,
                &detail.server.banner_url,
            ),
        };
        if let Some(flow) = self.image.take() {
            let (next, event) = flow.step(ui.ctx());
            self.image = next;
            match event {
                None => {}
                Some(ImageEvent::Applied) => {
                    self.removing = false;
                    self.status.clear();
                }
                Some(ImageEvent::Ready(data, kind)) => {
                    let http = app.client.http().clone();
                    self.load = Some(Pending::spawn(app.client, async move {
                        match part {
                            Part::Icon => http.upload_server_icon(id, kind, data).await,
                            Part::Banner => http.upload_server_banner(id, kind, data).await,
                        }
                    }));
                }
                Some(ImageEvent::Failed(m)) => self.status.error(ui, m),
            }
        }
        let busy = self.load.is_some() || self.image.as_ref().is_some_and(ImageFlow::preparing);
        let button = Button::new(upload)
            .small()
            .disabled(busy && self.removing)
            .pending((busy && !self.removing).then_some(texts::icon_uploading()));
        if ui.add(button).clicked() && !busy && self.image.is_none() {
            self.image = Some(ImageFlow::pick(ui.ctx(), pick, target));
        }
        if url.is_some() {
            let button = Button::new(common::remove())
                .small()
                .ghost()
                .disabled(busy && !self.removing)
                .pending((busy && self.removing).then_some(texts::icon_removing()));
            if ui.add(button).clicked() && !busy {
                self.removing = true;
                self.status.clear();
                let http = app.client.http().clone();
                self.load = Some(Pending::spawn(app.client, async move {
                    match part {
                        Part::Icon => http.remove_server_icon(id).await,
                        Part::Banner => http.remove_server_banner(id).await,
                    }
                }));
            }
        }
        if let Some((m, t)) = self.status.current(ui) {
            ui.add(InlineStatus::new(Some(&m), t));
        }
    }
}

/// "Banner": the banner at 3:1 once there is one, and what changes it.
pub(super) fn banner(ui: &mut Ui, app: &AppCtx, picture: &mut Picture, detail: &ServerDetail) {
    controls::column(ui, 480.0, |ui| {
        label(ui, texts::banner_label());
        if let Some(url) = &detail.server.banner_url
            && let ImageState::Ready(texture) = app.images.get(ui.ctx(), url)
        {
            let width = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(vec2(width, width / 3.0), Sense::hover());
            let round = corner(Theme::of(ui.ctx()).radius.sm);
            crate::images::paint_cover(ui.painter(), rect, round, &texture);
            ui.add_space(space::S2);
        }
        controls::row(ui, 8.0, control::SM, |ui| {
            picture.actions(ui, app, detail, Part::Banner);
        });
        ui.add_space(space::S1_5);
        controls::hint(ui, texts::banner_hint());
    });
    ui.add_space(space::S5);
}

/// `.server-tile.server-settings-icon`: 64px, radius 22, tint or image.
pub(super) fn icon_tile(ui: &mut Ui, app: &AppCtx, detail: &ServerDetail) {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
    let id = Id::unique(("gelabber-settings-tile", detail.server.id));
    let t = ui.ctx().animate_bool_with_time(
        id,
        response.hovered(),
        crate::theme::motion::time(ui.ctx(), crate::theme::motion::FEEDBACK),
    );
    let radius = 22.0 + (10.0 - 22.0) * t;
    let painter = ui.painter();
    // The rail's hover pill, 10px left of the tile.
    if t > 0.0 {
        let pill = Rect::from_center_size(
            pos2(rect.left() - 10.0 + 2.0, rect.center().y),
            vec2(4.0, 16.0 * t),
        );
        painter.rect_filled(
            pill,
            egui::CornerRadius {
                nw: 0,
                sw: 0,
                ne: 4,
                se: 4,
            },
            theme.c.muted,
        );
    }
    let texture =
        detail
            .server
            .icon_url
            .as_deref()
            .and_then(|u| match app.images.get(ui.ctx(), u) {
                ImageState::Ready(t) => Some(t),
                _ => None,
            });
    match texture {
        Some(tex) => {
            let uv = crate::images::cover_uv(tex.resolution_vec2(), rect.size());
            painter.add(
                egui::epaint::RectShape::filled(rect, corner(radius), Color32::WHITE)
                    .with_texture(tex.id(), uv),
            );
        }
        None => {
            painter.rect_filled(
                rect,
                corner(radius),
                theme.tile(tile_tone(&detail.server.id.to_string())),
            );
            let style = TextStyle::new(20.0, 600.0, 1.0).tracking(0.01);
            let b = Block::single(ui, &tile_initials(&detail.server.name), style, theme.c.text);
            b.paint(
                painter,
                pos2(
                    rect.center().x - b.width() / 2.0,
                    rect.center().y - b.height() / 2.0,
                ),
            );
        }
    }
}
