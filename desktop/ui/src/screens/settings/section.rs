//! A settings area opened at one of its sections by its address, such as
//! `/settings/audio#output` (web pages/settingsSection.ts): scrolled into
//! view, with the focus on the heading.

use egui::{Align, Context, Event, Id, Rect, Response, Sense, Ui};

use super::controls;
use crate::theme::Theme;

/// `SETTINGS_SECTIONS` of settingsAreas.ts, whose addresses the web takes
/// too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Input,
    Output,
    VoiceProcessing,
    Diagnostics,
    Password,
    Passkeys,
    TwoFactor,
    Devices,
    DeleteAccount,
    Language,
    ColorScheme,
    View,
    /// "Nachrichten" in "Darstellung"; [`Self::Messages`] is the one in
    /// "Benachrichtigungen".
    MessageContent,
    Camera,
    Live,
    Messages,
    Reactions,
    LiveNotices,
    Servers,
    LockScreen,
    Requests,
    TrustedDomains,
}

impl Section {
    pub const ALL: [Self; 22] = [
        Self::Input,
        Self::Output,
        Self::VoiceProcessing,
        Self::Diagnostics,
        Self::Password,
        Self::Passkeys,
        Self::TwoFactor,
        Self::Devices,
        Self::DeleteAccount,
        Self::Language,
        Self::ColorScheme,
        Self::View,
        Self::MessageContent,
        Self::Camera,
        Self::Live,
        Self::Messages,
        Self::Reactions,
        Self::LiveNotices,
        Self::Servers,
        Self::LockScreen,
        Self::Requests,
        Self::TrustedDomains,
    ];

    /// The area and the fragment of its address.
    pub(super) const fn address(self) -> (&'static str, &'static str) {
        match self {
            Self::Input => ("audio", "input"),
            Self::Output => ("audio", "output"),
            Self::VoiceProcessing => ("audio", "voice-processing"),
            Self::Diagnostics => ("audio", "diagnostics"),
            Self::Password => ("security", "password"),
            Self::Passkeys => ("security", "passkeys"),
            Self::TwoFactor => ("security", "two-factor"),
            Self::Devices => ("security", "devices"),
            Self::DeleteAccount => ("security", "delete-account"),
            Self::Language => ("appearance", "language"),
            Self::ColorScheme => ("appearance", "color-scheme"),
            Self::View => ("appearance", "view"),
            Self::MessageContent => ("appearance", "messages"),
            Self::Camera => ("video", "camera"),
            Self::Live => ("video", "live"),
            Self::Messages => ("notifications", "messages"),
            Self::Reactions => ("notifications", "reactions"),
            Self::LiveNotices => ("notifications", "live"),
            Self::Servers => ("notifications", "servers"),
            Self::LockScreen => ("notifications", "lock-screen"),
            Self::Requests => ("privacy", "requests"),
            Self::TrustedDomains => ("privacy", "trusted-domains"),
        }
    }

    pub fn href(self) -> String {
        let (area, id) = self.address();
        format!("/settings/{area}#{id}")
    }
}

/// The section the address names, until the reader takes over.
#[derive(Clone, Copy)]
struct Arrival {
    section: Section,
    /// The frame the area was drawn in last: after a gap it is opened anew.
    seen: u64,
    /// The area's top, which scrolls with it.
    origin: f32,
    /// The frame the section was drawn in first, and how far down the area
    /// it stood last.
    drawn: Option<(u64, f32)>,
    /// The reader scrolls or types: the page no longer moves by itself.
    done: bool,
}

fn arrival_id() -> Id {
    Id::unique("gelabber-settings-section")
}

/// The area lays itself out over a few frames.
const SETTLING: u64 = 4;

/// Reads the address before `area` draws into `ui`.
pub(super) fn follow(ui: &Ui, area: &str, fragment: &str) {
    let ctx = ui.ctx();
    let origin = ui.min_rect().top();
    let seen = ctx.cumulative_frame_nr();
    let acted = ctx.input(|i| i.events.iter().any(takes_over));
    let section = Section::ALL
        .into_iter()
        .find(|section| section.address() == (area, fragment));
    let here = arrival(ctx).filter(|a| Some(a.section) == section && seen <= a.seen + 1);
    let next = section.map(|section| Arrival {
        section,
        seen,
        origin,
        drawn: here.and_then(|a| a.drawn),
        done: here.is_some_and(|a| a.done || acted),
    });
    keep(ctx, next);
}

fn arrival(ctx: &Context) -> Option<Arrival> {
    ctx.data(|d| d.get_temp::<Option<Arrival>>(arrival_id()))
        .flatten()
}

fn keep(ctx: &Context, arrival: Option<Arrival>) {
    ctx.data_mut(|d| d.insert_temp(arrival_id(), arrival));
}

fn takes_over(event: &Event) -> bool {
    matches!(
        event,
        Event::Key { pressed: true, .. }
            | Event::PointerButton { pressed: true, .. }
            | Event::MouseWheel { .. }
            | Event::Touch { .. }
    )
}

/// The same address was asked for again: it opens there again.
pub(super) fn again(ctx: &Context) {
    keep(ctx, None);
}

/// Whether the address leads to `section` and the reader has not gone on.
pub(super) fn wanted(ctx: &Context, section: Section) -> bool {
    arrival(ctx).is_some_and(|a| a.section == section && !a.done)
}

/// Brings `response`, the heading of `section`, to the top with the focus
/// on it while the address leads there, also when what loads above it moves
/// it.
pub(super) fn arrive(ui: &Ui, section: Section, response: &Response) {
    let ctx = ui.ctx();
    let Some(mut arrival) = arrival(ctx).filter(|a| a.section == section && !a.done) else {
        return;
    };
    let now = ctx.cumulative_frame_nr();
    let down = response.rect.top() - arrival.origin;
    let first = arrival.drawn.map_or(now, |(first, _)| first);
    let settling = now <= first + SETTLING;
    let moved = arrival
        .drawn
        .is_some_and(|(_, was)| (was - down).abs() > 0.5);
    if settling {
        response.request_focus();
        ctx.request_repaint();
    }
    if settling || moved {
        // `scroll-margin-top`.
        let mut rect = response.rect;
        rect.min.y -= 16.0;
        ui.scroll_to_rect(rect, Some(Align::Min));
    }
    arrival.drawn = Some((first, down));
    keep(ctx, Some(arrival));
}

pub(super) fn heading_id(section: Section) -> Id {
    Id::unique(("gelabber-settings-section", section.address()))
}

/// The heading of `section`, painted at `rect`. Like a `tabindex="-1"`, Tab
/// does not stop at it.
pub(super) fn heading(ui: &Ui, section: Section, rect: Rect, title: &str) {
    let ctx = ui.ctx();
    let id = controls::scoped(ctx, heading_id(section));
    let focusable = wanted(ctx, section) || ctx.memory(|m| m.has_focus(id));
    let sense = if focusable {
        Sense::focusable_noninteractive()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, title));
    arrive(ui, section, &response);
    if response.has_focus() && crate::widgets::keyboard_focus(ctx) {
        let theme = Theme::of(ctx);
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
}
