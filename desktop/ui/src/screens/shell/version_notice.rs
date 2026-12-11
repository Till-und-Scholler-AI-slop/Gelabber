//! This app and the server more than one minor version apart (GEL-283): one
//! notice that says who has to update, in the update notice's look
//! ([`update::paint_notice`]). "Später" puts it away for this server
//! version until the next start. A server from before v0.15 names no
//! version, and nothing shows.

use egui::{Context, Id};
use gelabber_client::Client;
use gelabber_client::version::VersionGap;
use gelabber_i18n::app;

use crate::platform::update::{self, NoticeButton};

/// Where the update notice sits: below the shell's 52px header and clear
/// of the sign-in page's brand.
const TOP: f32 = 52.0 + 8.0;

fn dismissed() -> Id {
    Id::unique("gelabber-version-notice-dismissed")
}

pub fn show(ctx: &Context, client: &Client) {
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
                    primary: true,
                    external: true,
                },
                NoticeButton {
                    label: app::update_later(),
                    primary: false,
                    external: false,
                },
            ],
        ),
        VersionGap::ServerTooOld => (
            app::version_server_too_old(),
            vec![NoticeButton {
                label: app::update_later(),
                primary: false,
                external: false,
            }],
        ),
    };
    match update::paint_notice(
        ctx,
        "gelabber-version-notice",
        TOP,
        text,
        None,
        &buttons,
        true,
    ) {
        Some(0) if gap == VersionGap::AppTooOld => {
            crate::platform::open_link(ctx, &update::latest_release_page());
        }
        Some(_) => {
            ctx.data_mut(|d| d.insert_temp(dismissed(), server));
        }
        None => {}
    }
}
