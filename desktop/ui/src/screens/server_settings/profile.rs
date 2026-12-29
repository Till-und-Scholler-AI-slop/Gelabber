//! "Auftritt": the server as others see it. The card is the form
//! (card.rs); under it the accent colour members see here (GEL-232) and the
//! tag of a listed server (GEL-98). Pictures and colour apply at once, the
//! texts with the page's bar.

use egui::{Rect, Stroke, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ApiError, ListingSettings, RoleColor, Server, ServerDetail, ServerPatch};
use gelabber_i18n::{server_settings as texts, servers};
use uuid::Uuid;

use super::card::{self, Typed};
use super::directory::{self, Directory, label};
use super::pictures::{Part, Picture};
use super::{Load, State, description};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::rules::{Failure, FormErrors, field_message};
use crate::screens::settings::color_field::{self, Picked};
use crate::screens::settings::controls;
use crate::screens::settings::themes::{hex_of, parse_hex};
use crate::screens::shell::status_editor::{self, EmojiButton};
use crate::task::{Pending, poll};
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::{Popover, TextField};

const FIELDS: [&str; 4] = ["name", "description", "tag", "tag_emoji"];

/// The page's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Profile {
    /// Name and description as typed; `None` follows what the server
    /// holds.
    typed: Option<Typed>,
    tag: Option<Tag>,
    errors: FormErrors,
    save: Load<Saved>,
    pub(super) icon: Picture,
    pub(super) banner: Picture,
    accent: Accent,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tag {
    text: String,
    emoji: String,
}

impl Tag {
    fn of(settings: &ListingSettings) -> Self {
        Self {
            text: settings.tag.clone().unwrap_or_default(),
            emoji: settings.tag_emoji.clone().unwrap_or_default(),
        }
    }

    fn differs(&self, saved: &Self) -> bool {
        self.text.trim() != saved.text || self.emoji != saved.emoji
    }
}

struct Saved {
    server: Server,
    /// The listing with its new tag, where that changed.
    listing: Option<Result<ListingSettings, ApiError>>,
}

impl Typed {
    fn of(server: &Server) -> Self {
        Self {
            name: server.name.clone(),
            description: server.description.clone(),
        }
    }

    fn patch(&self, server: &Server) -> ServerPatch {
        let changed = |typed: &str, saved: &str| {
            let typed = typed.trim();
            (typed != saved).then(|| typed.to_owned())
        };
        ServerPatch {
            name: changed(&self.name, &server.name),
            description: changed(&self.description, &server.description),
            ..ServerPatch::default()
        }
    }
}

/// The listing whose tag the page edits: only a listed server has one.
fn tagged(directory: &Directory) -> Option<&ListingSettings> {
    directory.listing().filter(|settings| settings.listed)
}

impl Profile {
    fn tag_changed(&self, directory: &Directory) -> Option<&Tag> {
        let settings = tagged(directory)?;
        self.tag
            .as_ref()
            .filter(|tag| tag.differs(&Tag::of(settings)))
    }

    pub(super) fn unsaved(&self, server: &Server, directory: &Directory) -> bool {
        self.typed
            .as_ref()
            .is_some_and(|typed| typed.patch(server) != ServerPatch::default())
            || self.tag_changed(directory).is_some()
    }

    pub(super) fn saving(&self) -> bool {
        self.save.is_some()
    }

    pub(super) fn refusal(&self) -> Option<&str> {
        self.errors.form.as_deref()
    }

    pub(super) fn discard(&mut self) {
        self.typed = None;
        self.tag = None;
        self.errors = FormErrors::default();
    }

    pub(super) fn save(&mut self, app: &AppCtx, detail: &ServerDetail, directory: &Directory) {
        let server = &detail.server;
        let patch = self
            .typed
            .as_ref()
            .map(|typed| typed.patch(server))
            .unwrap_or_default();
        let tag = self.tag_changed(directory).cloned();
        let mut fields: Vec<(&str, String)> = Vec::new();
        let name = patch.name.as_deref().and_then(|name| {
            if name.is_empty() {
                Some("required")
            } else {
                (name.chars().count() > 100).then_some("too_long")
            }
        });
        if let Some(code) = name {
            fields.push(("name", field_message("name", code)));
        }
        // A listed server needs a description.
        let listed = tagged(directory).is_some();
        let described = patch.description.as_deref();
        if let Some(code) = described.and_then(|text| description::validate(text, listed)) {
            fields.push(("description", description::message(code).into()));
        }
        if let Some(code) = tag
            .as_ref()
            .and_then(|tag| directory::validate_tag(&tag.text, &tag.emoji))
        {
            let message = match code {
                "required" => texts::directory_tag_required(),
                _ => texts::directory_tag_invalid(),
            };
            fields.push(("tag", message.into()));
        }
        if !fields.is_empty() {
            self.errors.set_fields(fields);
            return;
        }
        self.errors = FormErrors::default();
        let http = app.client.http().clone();
        let mut now = server.clone();
        let listing = tag.zip(tagged(directory).cloned());
        self.save = Some(Pending::spawn(app.client, async move {
            if patch != ServerPatch::default() {
                now = http.update_server(now.id, &patch).await?.server;
            }
            let listing = match listing {
                Some((tag, settings)) => {
                    let body = directory::tag_body(&settings, &now, &tag.text, &tag.emoji);
                    Some(http.put_listing_settings(now.id, &body).await)
                }
                None => None,
            };
            Ok(Saved {
                server: now,
                listing,
            })
        }));
    }

    pub(super) fn poll(&mut self, ui: &Ui, app: &mut AppCtx, directory: &mut Directory) {
        self.icon.poll(ui, app);
        self.banner.poll(ui, app);
        self.accent.poll(app);
        let Some(result) = poll(&mut self.save) else {
            return;
        };
        let refused = |errors: &mut FormErrors, e: &ApiError| {
            description::refused(errors, &Failure::from_api(e), &FIELDS);
        };
        match result {
            Ok(saved) => {
                let id = saved.server.id;
                // What was typed since stays, unsaved.
                if self
                    .typed
                    .as_ref()
                    .is_some_and(|typed| typed.patch(&saved.server) == ServerPatch::default())
                {
                    self.typed = None;
                }
                app.client.server_saved(saved.server);
                match saved.listing {
                    Some(Ok(settings)) => {
                        directory.listing_saved(ui.ctx(), app, id, settings);
                        self.tag = None;
                    }
                    Some(Err(e)) => refused(&mut self.errors, &e),
                    None => {}
                }
            }
            Err(e) => refused(&mut self.errors, &e),
        }
    }
}

/// The page; true once Enter in one of its fields asks to save.
pub(super) fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    st: &mut State,
    detail: &ServerDetail,
) -> bool {
    let p = &mut st.profile;
    let server = &detail.server;
    p.icon.step(ui, app, server.id, Part::Icon);
    p.banner.step(ui, app, server.id, Part::Banner);
    let saved = Typed::of(server);
    let mut typed = p.typed.clone().unwrap_or_else(|| saved.clone());
    let pictures = (&mut p.icon, &mut p.banner);
    let mut submitted = card::show(ui, app, detail, &mut typed, pictures, &mut p.errors);
    p.typed = (typed != saved).then_some(typed);
    for picture in [&mut p.icon, &mut p.banner] {
        if let Some(why) = picture.failure(ui) {
            ui.add_space(space::S2);
            let danger = Theme::of(ui.ctx()).c.danger;
            let (id, role) = ("server-picture-failed", egui::Role::Alert);
            let width = ui.available_width();
            controls::read_paragraph(ui, id, role, &why, text::META, danger, width);
        }
    }
    ui.add_space(space::S6);
    p.accent.show(ui, app, server);
    if let Some(settings) = tagged(&st.directory) {
        ui.add_space(space::S6);
        let saved = Tag::of(settings);
        let mut tag = p.tag.clone().unwrap_or_else(|| saved.clone());
        submitted |= tag_field(ui, app, &mut p.errors, &mut tag);
        p.tag = (tag != saved).then_some(tag);
    }
    submitted
}

/// "Server-Tag": the emoji button, the text field, the hint and the error;
/// true once Enter asks to save it.
fn tag_field(ui: &mut Ui, app: &AppCtx, errors: &mut FormErrors, tag: &mut Tag) -> bool {
    const FIELD: &str = "directory-tag";
    const SIZE: f32 = 37.0;
    label(ui, texts::directory_tag());
    let row = ui.cursor().min;
    let error = ["tag", "tag_emoji"]
        .iter()
        .find_map(|field| errors.field(field))
        .map(str::to_owned);
    let left = row.x + SIZE + space::S2;
    let field_rect = Rect::from_min_max(pos2(left, row.y), pos2(left + 160.0, f32::INFINITY));
    let mut field_ui = ui.new_child(UiBuilder::new().max_rect(field_rect));
    let field = TextField::new(FIELD, &mut tag.text)
        .name(texts::directory_tag())
        .invalid(error.is_some())
        .show(&mut field_ui);
    super::lead_to(errors, &["tag", "tag_emoji"], &field.response);
    let mut edited = field.response.changed();
    let button = Rect::from_min_size(row, vec2(SIZE, SIZE));
    if let Some(me) = app.client.with_state(|s| s.me().map(|me| me.id)) {
        let looks = EmojiButton::status(FIELD, texts::directory_tag_emoji());
        let emoji = &mut tag.emoji;
        edited |= status_editor::emoji_field(ui, &looks, button, me, app.images, emoji);
    }
    ui.advance_cursor_after_rect(button);
    let c = Theme::of(ui.ctx()).c;
    let (note, color) = match &error {
        Some(error) => (error.as_str(), c.danger),
        None => (texts::directory_tag_hint(), c.muted),
    };
    ui.ctx()
        .accesskit_node_builder(field.response.id, |node| node.set_description(note));
    ui.add_space(space::S2);
    controls::paragraph(ui, note, text::META, color, ui.available_width());
    if edited {
        errors.clear_field("tag");
        errors.clear_field("tag_emoji");
    }
    field.submitted
}

/// "Akzentfarbe" (GEL-232): the colour members see here in place of that of
/// their theme. A choice applies at once; the open picker's once the
/// pointer lets go.
#[derive(Default)]
struct Accent {
    /// The colour on its way or being picked, "" for none; `None` follows
    /// what the server holds.
    shown: Option<String>,
    save: Load<Server>,
    open: bool,
    picked: Picked,
    /// The text of the hex field while it is typed in.
    typed: Option<String>,
}

fn hex(color: RoleColor) -> String {
    color
        .hex()
        .map_or_else(String::new, |hex| format!("#{hex:06x}"))
}

/// "Eigene" after the `count` colours at `area`: a plus, or the colour picked
/// as one's own.
fn own_swatch(ui: &mut Ui, area: Rect, count: usize, chosen: bool, now: &str) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let (rect, new_row) = super::roles::swatch_place(area, count);
    if new_row {
        ui.advance_cursor_after_rect(rect);
    }
    let label = texts::accent_own();
    let id = egui::Id::unique("server-accent-own");
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, label));
    let fill = parse_hex(now).filter(|_| chosen);
    let (painter, center) = (ui.painter(), rect.center());
    let hovered = response.hovered();
    let idle = if hovered { c.hover } else { c.panel };
    painter.circle_filled(center, 13.0, fill.unwrap_or(idle));
    painter.circle_stroke(center, 12.5, Stroke::new(1.0, c.border));
    if chosen {
        painter.circle_stroke(center, 14.0, Stroke::new(2.0, c.bg));
        painter.circle_stroke(center, 16.0, Stroke::new(2.0, c.text));
    } else {
        let color = if hovered { c.text } else { c.muted };
        icons::paint_centered(painter, Icon::Plus, rect, 14.0, color);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        painter.circle_stroke(center, 19.0, Stroke::new(2.0, c.focus));
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

impl Accent {
    fn poll(&mut self, app: &mut AppCtx) {
        match poll(&mut self.save) {
            Some(Ok(server)) => {
                let now = server.accent.clone().unwrap_or_default();
                app.client.server_saved(server);
                if self.shown.as_ref() == Some(&now) {
                    self.shown = None;
                }
            }
            Some(Err(e)) => {
                self.shown = None;
                app.toasts
                    .failure(servers::error_server_not_saved(), None, &e);
            }
            None => {}
        }
    }

    fn show(&mut self, ui: &mut Ui, app: &AppCtx, server: &Server) {
        let saved = server.accent.clone().unwrap_or_default();
        let mut now = self.shown.clone().unwrap_or_else(|| saved.clone());
        let before = now.clone();
        label(ui, texts::accent_label());
        ui.add_space(space::S1);
        let current = RoleColor::ALL.into_iter().find(|c| hex(*c) == now);
        // "Keine" first, as the only one that is no colour.
        let mut colors = vec![RoleColor::NoColor];
        colors.extend(RoleColor::PALETTE);
        let none = texts::accent_none();
        let id = "server-accent";
        let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 0.0));
        if let Some(color) = super::roles::swatches(ui, id, &colors, current, false, none) {
            now = hex(color);
            self.typed = None;
        }
        let anchor = own_swatch(ui, area, colors.len(), current.is_none(), &now);
        if anchor.clicked() {
            self.open = !self.open;
            self.picked = Picked::default();
            self.typed = None;
        }
        if self.open {
            let popover = Popover::new("server-accent-picker", anchor.rect);
            let shown = popover.show(ui.ctx(), |ui| self.picker(ui, &mut now));
            if shown.is_none() {
                self.open = false;
                self.typed = None;
            }
        }
        if now != before {
            self.shown = Some(now.clone());
        }
        let resting = !ui.input(|i| i.pointer.any_down());
        if now != saved && self.save.is_none() && resting && self.shown.is_some() {
            let http = app.client.http().clone();
            let id: Uuid = server.id;
            let patch = ServerPatch {
                accent: Some(now),
                ..ServerPatch::default()
            };
            self.save = Some(Pending::spawn(app.client, async move {
                Ok(http.update_server(id, &patch).await?.server)
            }));
        } else if now == saved && self.save.is_none() {
            self.shown = None;
        }
    }

    fn picker(&mut self, ui: &mut Ui, now: &mut String) {
        let mut color = parse_hex(now).unwrap_or(Theme::of(ui.ctx()).c.accent);
        if color_field::picker(ui, &mut color, &mut self.picked) {
            *now = hex_of(color);
            self.typed = None;
        }
        ui.add_space(space::S3);
        let mut text = self.typed.clone().unwrap_or_else(|| hex_of(color));
        let name = gelabber_i18n::themes::color_hex_label(texts::accent_label());
        let invalid = parse_hex(&text).is_none();
        let field = TextField::new(("server-accent", "hex"), &mut text)
            .name(&name)
            .invalid(invalid)
            .char_limit(7)
            .show(ui);
        if field.response.changed() {
            if parse_hex(&text).is_some() {
                *now = text.to_lowercase();
            }
            self.typed = Some(text);
        }
        if field.response.lost_focus() {
            self.typed = None;
        }
    }
}
