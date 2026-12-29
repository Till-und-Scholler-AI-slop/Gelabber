//! This app and the server more than one minor version apart (GEL-283): one
//! notice that says who has to update. "Später" puts it away for this server
//! version until the next start. A server from before v0.15 names no
//! version, and nothing shows.

use egui::{Id, Ui};
use gelabber_client::Client;
use gelabber_client::version::VersionGap;
use gelabber_i18n::app;

use crate::notices::{self, NoticeButton};
use crate::platform::update;

fn dismissed() -> Id {
    Id::unique("gelabber-version-notice-dismissed")
}

pub fn show(ui: &Ui, client: &Client) {
    let ctx = ui.ctx();
    let Some(gap) = client.version_gap() else {
        return;
    };
    let server = client.http().server_version().unwrap_or_default();
    if ctx.data(|d| d.get_temp::<String>(dismissed())).as_deref() == Some(server.as_str()) {
        return;
    }
    let (text, buttons) = match gap {
        VersionGap::AppTooOld => (
            app::version_app_too_old(),
            vec![
                NoticeButton {
                    label: app::update_download(),
                    external: true,
                },
                NoticeButton {
                    label: app::update_later(),
                    external: false,
                },
            ],
        ),
        VersionGap::ServerTooOld => (
            app::version_server_too_old(),
            vec![NoticeButton {
                label: app::update_later(),
                external: false,
            }],
        ),
    };
    match notices::said(ui, "version", text, &buttons, true) {
        Some(0) if gap == VersionGap::AppTooOld => {
            crate::platform::open_link(ctx, &update::latest_release_page());
        }
        Some(_) => {
            ctx.data_mut(|d| d.insert_temp(dismissed(), server));
        }
        None => {}
    }
}
