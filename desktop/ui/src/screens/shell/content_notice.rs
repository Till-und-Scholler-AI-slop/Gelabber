//! What stands in place of a marked channel or an 18+ server until the user
//! confirms it (GEL-264, web components/ContentNotice.tsx). "Ich bin 18 oder
//! älter" is what the user says of themselves; nothing checks it.

use egui::{Align, Layout, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{ChannelKind, ContentNotice, ContentWarning, OpState, State};
use gelabber_i18n::{common, servers as texts};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::route::Route;
use crate::screens::auth::layout;
use crate::theme::space;
use crate::widgets::Button;

/// The notice before the page of `route`, and its server.
pub fn of(app: &AppCtx, route: &Route) -> Option<(Uuid, ContentNotice)> {
    let (server, channel) = match *route {
        Route::Server(server) | Route::Whiteboard(server) => (server, None),
        Route::Channel(server, channel) => (server, Some(channel)),
        _ => return None,
    };
    let notice = app
        .client
        .with_state(|s| s.content_notice(server, channel))?;
    Some((server, notice))
}

pub fn title(warning: ContentWarning) -> &'static str {
    match warning {
        ContentWarning::Spoiler => texts::content_notice_spoiler(),
        ContentWarning::Adult => texts::content_notice_adult(),
    }
}

pub fn confirm_label(warning: ContentWarning) -> &'static str {
    match warning {
        ContentWarning::Spoiler => texts::content_notice_spoiler_confirm(),
        ContentWarning::Adult => texts::content_notice_adult_confirm(),
    }
}

/// What a channel with `warning` is marked with.
pub fn label(warning: ContentWarning) -> &'static str {
    match warning {
        ContentWarning::Spoiler => texts::channel_warning_spoiler(),
        ContentWarning::Adult => texts::channel_warning_adult(),
    }
}

/// What the notice stands before: "#name", the name of a voice channel or a
/// forum, or the server's.
fn place(s: &State, server: Uuid, notice: ContentNotice) -> Option<String> {
    let ContentNotice::Channel(id, _) = notice else {
        return s.server(server).map(|v| v.name.clone());
    };
    let channel = s.channel(id)?;
    Some(match channel.kind {
        ChannelKind::Voice | ChannelKind::Forum | ChannelKind::Media => channel.name().to_owned(),
        _ => format!("#{}", channel.name()),
    })
}

/// The card in the page's column.
pub fn show(ui: &mut Ui, app: &mut AppCtx, page: Rect, (server, notice): (Uuid, ContentNotice)) {
    let warning = notice.warning();
    let (place, confirming) = app.client.with_state(|s| {
        let op = s.op(&format!("acknowledge:{server}"));
        let confirming = matches!(op, Some(OpState::Pending));
        (place(s, server, notice), confirming)
    });
    let width = (page.width() - 2.0 * space::S6).min(384.0);
    let min = pos2(page.center().x - width / 2.0, page.top() + space::S10);
    layout::card_at(ui, app, min, width, |ui, app| {
        let top = ui.cursor().min;
        layout::heading(ui, title(warning));
        let heading =
            Rect::from_min_size(top, vec2(ui.available_width(), ui.cursor().top() - top.y));
        let heading = ui.interact(heading, ui.scope_id().with("title"), Sense::hover());
        crate::widgets::announce(&heading, egui::Role::Heading, title(warning));
        layout::message_lead(ui, &place.unwrap_or_default());
        ui.add_space(space::S6);
        let row = vec2(ui.available_width(), 36.0);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = space::S2;
            let label = confirm_label(warning);
            let confirm = Button::new(label)
                .primary()
                .pending(confirming.then_some(label));
            if ui.add(confirm).clicked() && !confirming {
                app.client.acknowledge_content(server, notice);
            }
            if warning == ContentWarning::Adult
                && ui.add(Button::new(common::back()).ghost()).clicked()
            {
                // Out of what the notice stands before: the channel's
                // server, or a page of no server at all.
                app.nav.navigate(&match notice {
                    ContentNotice::Channel(..) => Route::Server(server).path(),
                    ContentNotice::Server => Route::Dms.path(),
                });
            }
        });
    });
}
