//! The one choice of how the app looks (GEL-911), on Darstellung: a piece of
//! the chat in the theme's colours, light, dark or as the device, and a few
//! themes. The pointer on a theme shows it on the chat; a click takes it for
//! the whole app.

use egui::{Color32, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::ThemeDocument;
use gelabber_i18n::{common, settings, themes as texts};

use super::{
    DESKTOP, Op, SYSTEM, SyncView, active, change, choose_theme, contrast_offer, definition_of,
    desktop_theme, discard_pending, excerpt, into_pair, own_theme, pick_theme, presets, preview,
    resolve, retry, set_own_theme, sync_state, theme_name,
};
use crate::app::AppCtx;
use crate::screens::settings::controls::{self, Confirm, Named};
use crate::screens::settings::prefs;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Definition, Mode, Theme, corner, space};
use crate::widgets::{Button, focus_ring, keyboard_focus};

/// A theme to choose.
pub(super) struct Tile {
    pub id: String,
    pub look: Definition,
    /// Where the desktop's own colours come from.
    pub tip: Option<String>,
}

/// The themes of `mode`: Gelabber's own, the desktop's where it has one that
/// is light or dark as `mode`, and the account's own ones, with the rest of
/// the presets after them.
pub(super) fn themes_of(ctx: &egui::Context, doc: &ThemeDocument, mode: Mode) -> Vec<Tile> {
    let tile = |look: Definition| Tile {
        id: look.id.clone(),
        look,
        tip: None,
    };
    let desktop = desktop_theme(ctx).map(|(look, source)| Tile {
        id: DESKTOP.into(),
        look: Definition {
            name: texts::desktop_name().into(),
            ..look
        },
        tip: Some(source.hint()),
    });
    let own = doc.custom_themes.iter().rev().filter_map(definition_of);
    let mut built_in = presets().into_iter().filter(|look| look.mode == mode);
    let first = built_in.next().map(tile);
    // Those for more contrast last.
    let (contrast, rest): (Vec<_>, Vec<_>) = built_in.partition(Definition::is_high_contrast);
    first
        .into_iter()
        .chain(desktop.filter(|tile| tile.look.mode == mode))
        .chain(own.filter(|look| look.mode == mode).map(tile))
        .chain(rest.into_iter().chain(contrast).map(tile))
        .collect()
}

/// Whether the device chooses between the light and the dark theme.
pub(super) fn follows_device(ctx: &egui::Context, doc: &ThemeDocument) -> bool {
    active(ctx, doc) == SYSTEM
}

/// Whether the tile `id` is chosen: the theme in use, or both of the pair
/// where the device chooses between them.
pub(super) fn chosen(ctx: &egui::Context, doc: &ThemeDocument, id: &str) -> bool {
    if follows_device(ctx, doc) {
        doc.system.light == id || doc.system.dark == id
    } else {
        active(ctx, doc) == id
    }
}

/// Takes the theme of a tile: at once, or as the one for its mode where the
/// device chooses between light and dark.
pub(super) fn take(ctx: &egui::Context, app: &AppCtx, doc: &ThemeDocument, tile: &Tile) {
    if tile.id == DESKTOP || !follows_device(ctx, doc) {
        pick_theme(ctx, app, doc, &tile.id);
        return;
    }
    preview::end(ctx);
    let mut pair = doc.system.clone();
    into_pair(&mut pair, &tile.look);
    if pair != doc.system {
        change(ctx, app, Op::System(pair));
    }
}

// ----------------------------------------------------------------- tiles

/// Tiles side by side.
pub(super) struct Grid<'a> {
    pub id: &'a str,
    pub per_row: usize,
    /// How high a tile's picture is.
    pub picture: f32,
    pub name: TextStyle,
    /// Room at the end of a tile's name, for `over`.
    pub beside_name: f32,
    pub disabled: bool,
}

pub(super) const GAP: f32 = space::S3;
/// Between the picture and the name.
const UNDER_PICTURE: f32 = space::S1_5;

/// What the pointer or the keyboard is on, and what was pressed.
#[derive(Default)]
pub(super) struct Hit {
    pub pointed: Option<usize>,
    pub taken: Option<usize>,
}

/// Draws `tiles`, a picture of four colours over a name each. One Tab stop;
/// the arrows go from tile to tile and Enter takes one, as a click does.
/// `over` draws on a tile, at the end of its name.
pub(super) fn tiles(
    ui: &mut Ui,
    grid: Grid<'_>,
    tiles: &[Tile],
    is_chosen: impl Fn(&str) -> bool,
    mut over: impl FnMut(&mut Ui, Rect, usize, &Response),
) -> Hit {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let saturation = prefs::saturation(ui.ctx());
    let columns = grid.per_row as f32;
    let width = ui.available_width();
    let each = ((width - GAP * (columns - 1.0)) / columns).floor();
    let id = Id::unique(("gelabber-theme-tile", grid.id));
    let name = |tile: &Tile, style: TextStyle, color: Color32| {
        let mut job = text::job(&tile.look.name, style, color, Some(each - grid.beside_name));
        job.wrap.max_rows = 2;
        Block::new(ui, job, style)
    };
    let names: Vec<Block> = tiles
        .iter()
        .map(|tile| {
            let on = is_chosen(&tile.id);
            let style = if on {
                grid.name.weight(600.0)
            } else {
                grid.name
            };
            name(tile, style, c.text)
        })
        .collect();
    let first = tiles.iter().position(|tile| is_chosen(&tile.id));
    let stop = first.unwrap_or(0);
    let has_focus = (0..tiles.len()).find(|i| ui.memory(|m| m.has_focus(id.with(*i))));
    let mut hit = Hit::default();
    let mut next = None;
    let top = ui.cursor().min;
    let mut y = top.y;
    for (row, line) in tiles.chunks(grid.per_row).enumerate() {
        let start = row * grid.per_row;
        let words = names[start..start + line.len()]
            .iter()
            .map(Block::height)
            .fold(0.0, f32::max);
        let height = grid.picture + UNDER_PICTURE + words;
        for (column, tile) in line.iter().enumerate() {
            let i = start + column;
            let left = top.x + column as f32 * (each + GAP);
            let rect = Rect::from_min_size(pos2(left, y), vec2(each, height));
            let picture = Rect::from_min_size(rect.min, vec2(each, grid.picture));
            let on = is_chosen(&tile.id);
            let wid = id.with(i);
            let sense = match (grid.disabled, has_focus.unwrap_or(stop) == i) {
                (true, _) => Sense::hover(),
                (false, true) => Sense::click(),
                (false, false) => Sense::CLICK,
            };
            let response = ui.interact(rect, wid, sense);
            response.widget_info(|| {
                let name = &tile.look.name;
                egui::WidgetInfo::selected(egui::Role::RadioButton, !grid.disabled, on, name)
            });
            let keyboard = response.has_focus() && keyboard_focus(ui.ctx());
            let pointed = response.hovered() || keyboard;
            if pointed {
                hit.pointed = Some(i);
            }
            if response.has_focus() {
                next = controls::arrowed(ui, wid, i, tiles.len());
            }
            if response.clicked() {
                hit.taken = Some(i);
            }
            if ui.is_rect_visible(rect.expand(space::S2)) {
                excerpt::swatch(ui, picture, &tile.look, saturation, theme.radius.sm);
                // Neutral: amber is for what waits.
                let ring = match (on, pointed && !grid.disabled) {
                    (true, _) => Some(Stroke::new(2.0, c.text)),
                    (false, true) => Some(Stroke::new(1.0, c.border_strong)),
                    _ => None,
                };
                let painter = ui.painter();
                if let Some(ring) = ring {
                    painter.rect_stroke(
                        picture.expand(3.0),
                        corner(theme.radius.sm + 3.0),
                        ring,
                        StrokeKind::Inside,
                    );
                }
                if keyboard {
                    focus_ring(painter, picture.expand(3.0), theme.radius.sm + 3.0, &theme);
                }
                let at = pos2(rect.left(), picture.bottom() + UNDER_PICTURE);
                names[i].paint(painter, at);
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            } else if grid.disabled && ui.rect_contains_pointer(rect) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            }
            if let Some(tip) = &tile.tip {
                let side = crate::widgets::tooltip::Side::Above;
                crate::widgets::Tooltip::new(tip).on_hover(&response, side);
            }
            over(ui, rect, i, &response);
        }
        y += height + GAP;
    }
    if let Some(to) = next {
        ui.memory_mut(|m| m.request_focus(id.with(to)));
        let place = to / grid.per_row;
        let height = (y - top.y) / tiles.len().div_ceil(grid.per_row) as f32;
        let at = pos2(top.x, top.y + place as f32 * height);
        ui.scroll_to_rect(Rect::from_min_size(at, vec2(each, height)), None);
    }
    let used = (y - GAP - top.y).max(0.0);
    ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(width, used)));
    hit
}

// ----------------------------------------------------------- Darstellung

/// How many themes stand on Darstellung; the others are one step further.
const FEW: usize = 6;

#[derive(Default)]
pub struct Choice {
    /// The theme the pointer was on in the last frame.
    pointed: Option<Definition>,
}

/// Light, dark or as the device.
#[derive(Clone, Copy, PartialEq)]
enum Follows {
    Light,
    Dark,
    Device,
}

impl Follows {
    const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::Device];

    fn label(self) -> &'static str {
        match self {
            Self::Light => settings::appearance_mode_light(),
            Self::Dark => settings::appearance_mode_dark(),
            Self::Device => settings::appearance_mode_system(),
        }
    }

    /// Changes to it, with the account's theme of that mode.
    fn take(self, ctx: &egui::Context, app: &AppCtx, doc: &ThemeDocument) {
        let id = match self {
            Self::Light => &doc.system.light,
            Self::Dark => &doc.system.dark,
            Self::Device => SYSTEM,
        };
        pick_theme(ctx, app, doc, id);
    }
}

/// The excerpt, light, dark or as the device, and the few themes; true when
/// all of them are asked for.
pub fn choice(ui: &mut Ui, app: &AppCtx, s: &mut Choice) -> bool {
    let ctx = ui.ctx().clone();
    let sync = sync_state(&ctx, app);
    let doc = &sync.doc;
    let id = active(&ctx, doc);
    let shown = resolve(&ctx, doc, &id);
    excerpt::show(ui, s.pointed.as_ref().unwrap_or(&shown), false);
    ui.add_space(space::S2);

    // Not loaded yet, or stuck on a change the server did not take: nothing
    // can be chosen, and it says so (GEL-447). Not while a choice saves:
    // that would drop the keyboard's focus.
    let disabled = !sync.ready && !sync.saving;
    let follows = match (id == SYSTEM, shown.mode) {
        (true, _) => Follows::Device,
        (false, Mode::Light) => Follows::Light,
        (false, Mode::Dark) => Follows::Dark,
    };
    let labels = Follows::ALL.map(Follows::label);
    let at = Follows::ALL.iter().position(|f| *f == follows);
    let size = vec2(controls::segments_width(ui, &labels), controls::SEGMENTS);
    let named = settings::appearance_color_scheme();
    let picked = controls::setting_row(ui, named, size, |ui| {
        controls::segments(ui, "color-scheme", named, &labels, at, disabled)
    });
    ui.add_space(space::S2);

    let modes: &[Mode] = match follows {
        Follows::Light => &[Mode::Light],
        Follows::Dark => &[Mode::Dark],
        Follows::Device => &[Mode::Light, Mode::Dark],
    };
    let mut pointed = None;
    for mode in modes {
        if follows == Follows::Device {
            let name = match mode {
                Mode::Light => texts::mode_light(),
                Mode::Dark => texts::mode_dark(),
            };
            let c = Theme::of(&ctx).c;
            let words = Block::single(ui, name, text::GROUP, c.muted);
            text::show(ui, &words);
            ui.add_space(space::S2);
        }
        let mut few = themes_of(&ctx, doc, *mode);
        // The chosen one is among them, wherever it stands on the page of
        // all themes.
        let is_chosen = |id: &str| chosen(&ctx, doc, id);
        if let Some(i) = few.iter().position(|tile| is_chosen(&tile.id))
            && i >= FEW
        {
            few.swap(i, FEW - 1);
        }
        few.truncate(FEW);
        let grid = Grid {
            id: match mode {
                Mode::Light => "light",
                Mode::Dark => "dark",
            },
            per_row: if ui.available_width() < 540.0 { 3 } else { FEW },
            picture: 56.0,
            name: text::META,
            beside_name: 0.0,
            disabled,
        };
        let hit = tiles(ui, grid, &few, is_chosen, |_, _, _, _| {});
        if let Some(i) = hit.taken.filter(|_| sync.ready) {
            take(&ctx, app, doc, &few[i]);
        }
        if let Some(i) = hit.pointed {
            pointed = Some(few.swap_remove(i).look);
        }
        ui.add_space(space::S4);
    }
    if s.pointed != pointed {
        s.pointed = pointed;
        ctx.request_repaint();
    }
    if let Some(i) = picked.filter(|_| sync.ready) {
        Follows::ALL[i].take(&ctx, app, doc);
    }
    let all = controls::page_row(ui, settings::appearance_more_themes(), None);
    sync_box(ui, app, &sync);
    all
}

/// Offers the theme with high contrast where the device asks for more.
pub fn wanted_more_contrast(ui: &mut Ui, app: &AppCtx) {
    let ctx = ui.ctx().clone();
    let sync = sync_state(&ctx, app);
    let shown = resolve(&ctx, &sync.doc, &active(&ctx, &sync.doc));
    let Some(offer) = contrast_offer(&ctx, &shown) else {
        return;
    };
    let mut wanted = false;
    let message = texts::contrast_hint_text();
    status_box(ui, "contrast", message, &mut |ui| {
        let label = texts::contrast_hint_use(&offer.name);
        let button = Button::new(&label).small().disabled(!sync.ready);
        wanted = ui.add(button).clicked();
        let later = Button::new(texts::contrast_hint_dismiss()).small().ghost();
        if ui.add(later).clicked() {
            prefs::update(&ctx, |p| p.contrast_hint_dismissed = true);
        }
    });
    if wanted {
        choose_theme(&ctx, app, &sync.doc, &offer.id);
    }
}

/// What only few people change about themes: another one on this device, and
/// the servers' accent colours.
pub fn device_rows(ui: &mut Ui, app: &AppCtx) {
    let ctx = ui.ctx().clone();
    let sync = sync_state(&ctx, app);
    let doc = &sync.doc;
    let mut here = own_theme(&ctx, doc).is_some();
    let kept = here.then(|| texts::device_on(&theme_name(doc, &doc.active)));
    let named = Named::new(texts::device_label()).hint(kept.as_deref());
    if controls::switch_row(ui, "device-theme", named, &mut here, false) {
        let id = here.then(|| active(&ctx, doc));
        set_own_theme(&ctx, id);
    }
    let mut on = doc.use_server_accents;
    let name = texts::server_accents_label();
    if controls::switch_row(ui, "server-accents", name, &mut on, !sync.ready) {
        change(&ctx, app, Op::ServerAccents(on));
    }
}

// ---------------------------------------------------------------- boxes

/// Why the account's themes are not there or a change is not saved, with
/// what can be done about it. Nothing while all is well.
pub(super) fn sync_box(ui: &mut Ui, app: &AppCtx, sync: &SyncView) {
    let ctx = ui.ctx().clone();
    if let Some(true) = controls::answer(&ctx, "theme-account") {
        discard_pending(&ctx, app);
    }
    let Some(error) = sync.error.as_deref().filter(|_| !sync.saving) else {
        return;
    };
    status_box(ui, "sync", error, &mut |ui| {
        let label = if sync.pending {
            texts::action_retry_apply()
        } else {
            common::try_again()
        };
        if ui.add(Button::new(label).small()).clicked() {
            retry(&ctx, app);
        }
        let saved = Button::new(texts::action_load_saved()).small().ghost();
        if sync.pending && ui.add(saved).clicked() {
            controls::ask(
                &ctx,
                Confirm::danger(
                    "theme-account",
                    texts::discard_pending_title(),
                    Some(texts::discard_pending_message()),
                    texts::action_load_saved(),
                ),
            );
        }
    });
}

/// A line that is read out, on a surface of its own, with `buttons` under it.
pub(super) fn status_box(ui: &mut Ui, id: &str, message: &str, buttons: &mut dyn FnMut(&mut Ui)) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    ui.add_space(space::S2);
    let place = ui.available_rect_before_wrap();
    let behind = ui.painter().add(egui::Shape::Noop);
    let inner = place.shrink2(vec2(space::S4, space::S3));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    child.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let width = inner.width();
    let line = controls::paragraph(&mut child, message, text::UI, c.text, width);
    let id = Id::unique(("gelabber-theme-status", id));
    let status = child.interact(line, id, Sense::hover());
    crate::widgets::announce(&status, egui::Role::Status, message);
    child.add_space(space::S2);
    child.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
        buttons(ui);
    });
    let bottom = child.min_rect().bottom() + space::S3;
    let rect = Rect::from_min_max(place.min, pos2(place.right(), bottom));
    let shape = egui::epaint::RectShape::filled(rect, corner(theme.radius.lg), c.panel);
    ui.painter().set(behind, shape);
    ui.advance_cursor_after_rect(rect);
    ui.add_space(space::S2);
}
