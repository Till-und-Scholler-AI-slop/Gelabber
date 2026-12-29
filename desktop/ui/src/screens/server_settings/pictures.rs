//! The server's picture and its banner (GEL-130): both apply at once,
//! through the crop dialog.

use egui::Ui;
use gelabber_client::Server;
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::Load;
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message};
use crate::screens::settings::controls::{ImageEvent, ImageFlow, Status};
use crate::task::{Pending, poll};
use crate::widgets::crop::CropTarget;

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
    /// The picked file on its way through the crop dialog.
    pub(super) image: Option<ImageFlow>,
}

impl Picture {
    pub(super) fn poll(&mut self, ui: &Ui, app: &AppCtx) {
        match poll(&mut self.load) {
            None => {}
            Some(Ok(server)) => app.client.server_saved(server),
            Some(Err(e)) => self.status.error(
                ui,
                failure_message(&Failure::from_api(&e), chrono::Utc::now()),
            ),
        }
    }

    /// Whether a new picture is on its way, or the old one leaves.
    pub(super) fn busy(&self) -> bool {
        self.load.is_some() || self.image.as_ref().is_some_and(ImageFlow::preparing)
    }

    /// Opens the file chooser.
    pub(super) fn pick(&mut self, ctx: &egui::Context, part: Part) {
        if self.busy() || self.image.is_some() {
            return;
        }
        let (title, target) = match part {
            Part::Icon => (texts::icon_pick_label(), CropTarget::SERVER_IMAGE),
            Part::Banner => (texts::banner_pick_label(), CropTarget::BANNER),
        };
        self.image = Some(ImageFlow::pick(ctx, title, target));
    }

    pub(super) fn remove(&mut self, app: &AppCtx, server: Uuid, part: Part) {
        self.status.clear();
        let http = app.client.http().clone();
        self.load = Some(Pending::spawn(app.client, async move {
            match part {
                Part::Icon => http.remove_server_icon(server).await,
                Part::Banner => http.remove_server_banner(server).await,
            }
        }));
    }

    /// The chosen file's way through the crop dialog to the server.
    pub(super) fn step(&mut self, ui: &Ui, app: &AppCtx, server: Uuid, part: Part) {
        let Some(flow) = self.image.take() else {
            return;
        };
        let (next, event) = flow.step(ui.ctx());
        self.image = next;
        match event {
            None => {}
            Some(ImageEvent::Applied) => self.status.clear(),
            Some(ImageEvent::Ready(data, kind)) => {
                let http = app.client.http().clone();
                self.load = Some(Pending::spawn(app.client, async move {
                    match part {
                        Part::Icon => http.upload_server_icon(server, kind, data).await,
                        Part::Banner => http.upload_server_banner(server, kind, data).await,
                    }
                }));
            }
            Some(ImageEvent::Failed(m)) => self.status.error(ui, m),
        }
    }

    /// Why the last change failed.
    pub(super) fn failure(&mut self, ui: &Ui) -> Option<String> {
        self.status.current(ui).map(|(message, _)| message)
    }
}
