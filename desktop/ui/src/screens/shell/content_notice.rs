//! What stands in place of a marked channel or an 18+ server until the user
//! confirms it (GEL-264, web components/ContentNotice.tsx). "Ich bin 18 oder
//! älter" is what the user says of themselves; nothing checks it.

use egui::{Align, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{ChannelKind, ContentNotice, ContentWarning, OpState, State};
use gelabber_i18n::{common, servers as texts};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::route::Route;
use crate::screens::chat::header;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, space};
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

/// How high its buttons are.
const BUTTON: f32 = 36.0;

/// What the notice stands before: the channel and its kind, or the server.
fn place(s: &State, server: Uuid, notice: ContentNotice) -> Option<(String, Option<ChannelKind>)> {
    let ContentNotice::Channel(id, _) = notice else {
        return s.server(server).map(|v| (v.name.clone(), None));
    };
    let channel = s.channel(id)?;
    Some((channel.name().to_owned(), Some(channel.kind)))
}

/// The notice in the middle of the page, a channel's below its header.
pub fn show(ui: &mut Ui, app: &mut AppCtx, page: Rect, (server, notice): (Uuid, ContentNotice)) {
    let warning = notice.warning();
    let (place, kind, confirming) = app.client.with_state(|s| {
        let op = s.op(&format!("acknowledge:{server}"));
        let confirming = matches!(op, Some(OpState::Pending));
        let (place, kind) = place(s, server, notice).unzip();
        (place.unwrap_or_default(), kind.flatten(), confirming)
    });
    let below = match kind {
        Some(kind) => {
            header::plain(ui, page, &place, kind);
            page.with_min_y(page.top() + header::HEIGHT)
        }
        None => page,
    };
    let c = Theme::of(ui.ctx()).c;
    let width = (page.width() - 2.0 * space::S6).min(384.0);
    let title = title(warning);
    let line = |words: &str, style: TextStyle, color| {
        let mut job = text::job(words, style, color, Some(width));
        job.halign = Align::Center;
        Block::new(ui, job, style)
    };
    let heading = line(title, text::TITLE_SM, c.text);
    // The header says a channel's name; a server's stands here.
    let lead = kind.is_none().then(|| line(&place, text::BODY, c.muted));
    let lead_h = lead.as_ref().map_or(0.0, |l| space::S1 + l.height());

    let label = confirm_label(warning);
    let confirm = Button::new(label)
        .primary()
        .pending(confirming.then_some(label));
    let back = (warning == ContentWarning::Adult).then(|| Button::new(common::back()).ghost());
    let confirm_w = confirm.natural_width(ui);
    let back_w = back.as_ref().map_or(0.0, |b| b.natural_width(ui));
    // Beside each other, or where the page is narrow below each other.
    let row_w = confirm_w + back_w + if back.is_some() { space::S2 } else { 0.0 };
    let beside = row_w <= width;
    let rows = if beside || back.is_none() { 1.0 } else { 2.0 };
    let buttons_h = rows * BUTTON + (rows - 1.0) * space::S2;

    let height = heading.height() + lead_h + space::S6 + buttons_h;
    let middle = below.center().x;
    let mut y = (below.center().y - height / 2.0).max(below.top() + space::S4);
    heading.paint(ui.painter(), pos2(middle, y));
    let at = Rect::from_min_size(pos2(middle - width / 2.0, y), vec2(width, heading.height()));
    let named = ui.interact(at, ui.scope_id().with("title"), Sense::hover());
    crate::widgets::announce(&named, egui::Role::Heading, title);
    y += heading.height();
    if let Some(lead) = &lead {
        lead.paint(ui.painter(), pos2(middle, y + space::S1));
        let at = Rect::from_min_size(
            pos2(middle - width / 2.0, y + space::S1),
            vec2(width, lead.height()),
        );
        let said = ui.interact(at, ui.scope_id().with("place"), Sense::hover());
        crate::widgets::announce(&said, egui::Role::Label, &place);
        y += lead_h;
    }
    y += space::S6;
    let slot = |left: f32, top: f32, w: f32| Rect::from_min_size(pos2(left, top), vec2(w, BUTTON));
    let (confirm_at, back_at) = if beside {
        let left = middle - row_w / 2.0;
        (
            slot(left + row_w - confirm_w, y, confirm_w),
            slot(left, y, back_w),
        )
    } else {
        (
            slot(middle - confirm_w / 2.0, y, confirm_w),
            slot(middle - back_w / 2.0, y + BUTTON + space::S2, back_w),
        )
    };
    if ui.put(confirm_at, confirm).clicked() && !confirming {
        app.client.acknowledge_content(server, notice);
    }
    if let Some(back) = back
        && ui.put(back_at, back).clicked()
    {
        // Out of what the notice stands before: the channel's server, or a
        // page of no server at all.
        app.nav.navigate(&match notice {
            ContentNotice::Channel(..) => Route::Server(server).path(),
            ContentNotice::Server => Route::Dms.path(),
        });
    }
}
