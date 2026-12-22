//! The text a server's owner wrote for its overview (GEL-156, web
//! pages/Welcome.tsx): the block at the top of the page, which a member may
//! collapse until the text changes, or the way to write one.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use egui::{Color32, Id, Mesh, Rect, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{Permission, ServerDetail, Welcome};
use gelabber_i18n::servers;

use super::common::{click, focus_visible, line, paint_mid, server_icon};
use super::state;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::initials::{tile_initials, tile_tone};
use crate::screens::chat::content::{self, ContentAction, Laid, Mentions};
use crate::screens::chat::own_emoji::OwnEmoji;
use crate::screens::chat::{clipboard, mentions, open_message_link};
use crate::screens::settings::prefs;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Button, announce};

/// `.overview-welcome`: the border and the padding inside it.
const PAD: egui::Margin = egui::Margin {
    left: 17,
    right: 13,
    top: 13,
    bottom: 13,
};
const PICTURE: f32 = 32.0;
/// A longer text is cut off here, so that the calls stay on the page.
const MAX_HEIGHT: f32 = 320.0;
const FADE: f32 = 48.0;
const MORE: TextStyle = TextStyle::new(13.0, 500.0, 1.4);

/// How the reader sees one server's text while the app runs.
#[derive(Default)]
pub struct View {
    /// The text it is about; a new one starts cut off again.
    updated_at: DateTime<Utc>,
    whole: bool,
    revealed: HashSet<usize>,
}

/// `text` as the overview and the settings' preview show it: a message's
/// formatting, the server's channels and emoji, but it names nobody.
pub fn lay_out(
    ui: &Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    text: &str,
    width: f32,
    revealed: &HashSet<usize>,
) -> Laid {
    let channels = app.client.with_state(mentions::known_channels);
    let mentions = Mentions {
        names: &HashMap::new(),
        roles: &HashMap::new(),
        channels: &channels,
        me: None,
        everyone: false,
        mentions: &[],
        mention_roles: &[],
        replied: None,
        own: Some(OwnEmoji {
            list: &detail.emoji,
            images: app.images,
        }),
        spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(false),
    };
    content::layout(ui, text, width, &mentions, revealed, None)
}

/// The height of `laid` with its margins.
pub fn height(laid: &Laid) -> f32 {
    laid.margin_top + laid.height + laid.margin_bottom
}

/// Does what a click in the text asked for.
pub fn act(ui: &Ui, app: &mut AppCtx, action: ContentAction, revealed: &mut HashSet<usize>) {
    match action {
        ContentAction::OpenLink(href) => open_message_link(ui.ctx(), app, &href),
        ContentAction::OpenChannel(server, channel) => app
            .nav
            .navigate(&crate::route::Route::Channel(server, channel).path()),
        ContentAction::RevealSpoiler(n) => {
            revealed.insert(n);
        }
        ContentAction::CopyCode(_, text) => {
            clipboard::copy(ui.ctx(), &text);
        }
        // It names nobody.
        ContentAction::RoleCard(..) | ContentAction::Person { .. } => {}
    }
}

/// Draws the block `gap` under `y`, or without a text the way to write one
/// for whoever may, unless `offered` in the first steps already. Returns the
/// bottom.
pub fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    offered: bool,
    (left, y, width): (f32, f32, f32),
    gap: f32,
) -> f32 {
    match &detail.welcome {
        Some(Some(welcome)) => block(ui, app, detail, welcome, (left, y + gap, width)),
        Some(None) if !offered && detail.server.can(Permission::ManageServer) => {
            let label = servers::welcome_text_add();
            let button = || Button::new(label).small().ghost().icon(Icon::Pencil);
            let size = vec2(button().natural_width(ui), 32.0);
            let rect = Rect::from_min_size(pos2(left, y + gap), size);
            if ui.put(rect, button()).clicked() {
                open_settings(app, detail);
            }
            rect.bottom()
        }
        _ => y,
    }
}

/// Where the text is written.
pub fn open_settings(app: &mut AppCtx, detail: &ServerDetail) {
    let server = detail.server.id;
    app.nav
        .navigate(&format!("/s/{server}/settings#server-settings-allgemein"));
}

fn block(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    welcome: &Welcome,
    (left, top, width): (f32, f32, f32),
) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let server = &detail.server;
    let me = app.client.with_state(|s| s.me().map(|m| m.id));
    let collapsed = state::memory(ui.ctx(), me)
        .collapsed_welcome
        .get(&server.id)
        == Some(&welcome.updated_at);
    let mut view = state::with(ui.ctx(), |s| s.welcome.remove(&server.id))
        .filter(|view| view.updated_at == welcome.updated_at)
        .unwrap_or_else(|| View {
            updated_at: welcome.updated_at,
            ..View::default()
        });

    let inner_left = left + PAD.leftf();
    let inner = (width - PAD.sum().x).max(0.0);
    let head = Rect::from_min_size(pos2(inner_left, top + PAD.topf()), vec2(inner, PICTURE));
    let laid = (!collapsed).then(|| lay_out(ui, app, detail, &welcome.text, inner, &view.revealed));
    let full = laid.as_ref().map_or(0.0, height);
    let long = full > MAX_HEIGHT + 1.0;
    let cut = long && !view.whole;
    let text = Rect::from_min_size(
        pos2(inner_left, head.bottom() + 10.0),
        vec2(inner, if cut { MAX_HEIGHT } else { full }),
    );
    let more = if view.whole {
        servers::welcome_text_less()
    } else {
        servers::welcome_text_more()
    };
    let more = Block::single(ui, more, MORE, c.muted);
    let bottom = match (collapsed, long) {
        (true, _) => head.bottom(),
        (false, false) => text.bottom(),
        (false, true) => text.bottom() + 8.0 + more.height(),
    } + PAD.bottomf();
    ui.painter().rect(
        Rect::from_min_max(pos2(left, top), pos2(left + width, bottom)),
        corner(theme.radius.lg),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );

    if header(ui, app, detail, head, collapsed) {
        state::remember(ui.ctx(), me, |m| {
            if collapsed {
                m.collapsed_welcome.remove(&server.id);
            } else {
                m.collapsed_welcome.insert(server.id, welcome.updated_at);
            }
        });
    }
    if let Some(laid) = laid {
        let mut child = ui.new_child(UiBuilder::new().max_rect(text));
        child.set_clip_rect(text.intersect(ui.clip_rect()));
        let from = widget_count(ui);
        let painted = laid.paint(
            &mut child,
            text.min + vec2(0.0, laid.margin_top),
            Id::unique(("overview-welcome", server.id)),
            true,
            None,
        );
        if cut {
            fade(child.painter(), text, c.surface);
            // Tab reaches a link in the part that is cut off: show it.
            view.whole = focused_below(ui, from, text.bottom());
        }
        if long {
            let at = pos2(inner_left, text.bottom() + 8.0);
            if more_button(ui, &more, at, view.whole) {
                view.whole = !view.whole;
            }
        }
        if let Some(action) = painted.action {
            act(ui, app, action, &mut view.revealed);
        }
    }
    state::with(ui.ctx(), |s| s.welcome.insert(server.id, view));
    bottom
}

/// The server's picture and name, and the button that collapses the block;
/// true when it was clicked.
fn header(ui: &mut Ui, app: &AppCtx, detail: &ServerDetail, head: Rect, collapsed: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let server = &detail.server;
    server_icon(
        ui,
        app.images,
        Rect::from_min_size(head.min, vec2(PICTURE, PICTURE)),
        server.icon_url.as_deref(),
        &tile_initials(&server.name),
        theme.tile(tile_tone(&server.id.to_string())),
        12.0,
    );
    let label = if collapsed {
        servers::welcome_text_expand()
    } else {
        servers::welcome_text_collapse()
    };
    let button = Button::new(label).small().ghost();
    let button_at = Rect::from_min_max(
        pos2(head.right() - button.natural_width(ui), head.top()),
        head.max,
    );
    let x = head.left() + PICTURE + 12.0;
    let room = (button_at.left() - 12.0 - x).max(0.0);
    let name = line(
        ui,
        &server.name,
        TextStyle::new(14.0, 600.0, 1.3),
        theme.c.text,
        room,
    );
    paint_mid(ui.painter(), &name, x, head.center().y);
    let heading = ui.interact(
        Rect::from_min_size(
            pos2(x, head.center().y - name.height() / 2.0),
            vec2(name.width().min(room), name.height()),
        ),
        Id::unique("overview-welcome-name"),
        egui::Sense::hover(),
    );
    announce(&heading, egui::Role::Heading, &server.name);
    let response = ui.put(button_at, button);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(!collapsed));
    response.clicked()
}

/// "Mehr anzeigen" or "Weniger anzeigen" at `at`; true when clicked.
fn more_button(ui: &Ui, label: &Block, at: egui::Pos2, whole: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let rect = Rect::from_min_size(at, label.size());
    let response = click(ui, rect, Id::unique("overview-welcome-more"));
    announce(&response, egui::Role::Button, &label.visible_text());
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(whole));
    let color = response.hovered().then_some(theme.c.accent_text);
    label.paint_tinted(ui.painter(), at, color);
    focus_visible(ui, &response, rect, theme.radius.sm);
    response.clicked()
}

/// The last lines of a text that is cut off, running into `ground`.
fn fade(painter: &egui::Painter, text: Rect, ground: Color32) {
    let top = text.bottom() - FADE;
    let mut mesh = Mesh::default();
    for (y, color) in [(top, ground.gamma_multiply(0.0)), (text.bottom(), ground)] {
        mesh.colored_vertex(pos2(text.left(), y), color);
        mesh.colored_vertex(pos2(text.right(), y), color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

fn widget_count(ui: &Ui) -> usize {
    let layer = ui.layer_id();
    ui.ctx()
        .viewport(|v| v.this_pass.widgets.get_layer(layer).count())
}

/// Whether one of the widgets added since there were `from` has the focus
/// and ends below `limit`.
fn focused_below(ui: &Ui, from: usize, limit: f32) -> bool {
    let Some(focused) = ui.memory(|m| m.focused()) else {
        return false;
    };
    let layer = ui.layer_id();
    ui.ctx().viewport(|v| {
        let mut added = v.this_pass.widgets.get_layer(layer).skip(from);
        added.any(|w| w.id == focused && w.sense.is_focusable() && w.rect.bottom() > limit)
    })
}
