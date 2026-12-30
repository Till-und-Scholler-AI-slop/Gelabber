//! The GIF picker in the composer's tray (tray.rs): the account's
//! favourites, topics and trending GIFs, a search after 550ms of typing, a
//! grid of tiles, "Weitere GIFs anzeigen" and the KLIPY attribution. And
//! the star a GIF has here and in a message.

use egui::{Color32, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{ApiError, Client, Gif, GifFavourites, GifPage, GifPick, PickedGif};
use gelabber_i18n::{chat as texts, common};

use super::emoji::{LINE, LINE_GAP};
use crate::icons::{self, Icon};
use crate::images::{Fit, ImageState, Images, cover_uv};
use crate::task::{Pending, poll};
use crate::text::Block;
use crate::theme::{Theme, corner};
use crate::widgets::scroll;
use crate::widgets::tooltip::{Side, Tooltip};

const DEBOUNCE: f64 = 0.55;
const TILE_H: f32 = 112.0;
/// A tile's width at least.
const TILE_W: f32 = 130.0;
/// A topic's width at least.
const TOPIC_W: f32 = 84.0;
const GAP: f32 = 6.0;
/// Favourites shown before "Alle … anzeigen": two rows, so the topics and
/// trending GIFs stay in reach below a long list.
const FAVOURITES_SHOWN: usize = 6;

#[derive(Default)]
pub struct GifState {
    input: String,
    changed_at: f64,
    query: Option<String>,
    gifs: Vec<Gif>,
    next: Option<u32>,
    error: Option<ApiError>,
    request: Option<Pending<Result<GifPage, ApiError>>>,
    more: bool,
    mounted: bool,
    all_favourites: bool,
}

/// The longest search the server takes.
const SEARCH_MAX: usize = 100;

impl GifState {
    /// The picker as it opens with `search` in its field.
    pub fn searching(search: &str) -> Self {
        Self {
            input: search.chars().take(SEARCH_MAX).collect(),
            ..Self::default()
        }
    }
}

/// What there is to say where the GIFs are not.
fn status(state: &GifState) -> Option<String> {
    if state.request.is_some() && !state.more {
        return Some(texts::gif_loading().into());
    }
    if let Some(error) = &state.error {
        return Some(match error.code() {
            "rate_limited" | "upstream_quota" | "upstream_unavailable" => {
                crate::rules::error_message(error.code()).to_owned()
            }
            _ if state.gifs.is_empty() => texts::gif_failed().into(),
            _ => texts::gif_more_failed().into(),
        });
    }
    state.gifs.is_empty().then(|| texts::gif_none().into())
}

fn fetch(client: &Client, query: &str, page: Option<u32>) -> Pending<Result<GifPage, ApiError>> {
    let http = client.http().clone();
    let query = query.to_owned();
    Pending::spawn(client, async move {
        if query.is_empty() {
            http.gifs_trending(page).await
        } else {
            http.gifs_search(&query, page).await
        }
    })
}

/// What a GIF's star does (`GifStar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Star {
    Add,
    Kept,
    /// The list holds as many as it may: the star says so instead of
    /// dropping the oldest.
    Full,
}

impl Star {
    /// `None` until the list is read: a star shown before could be wrong.
    pub fn of(favourites: Option<&GifFavourites>, gif: &Gif) -> Option<Self> {
        let list = favourites?;
        Some(if list.kept(gif).is_some() {
            Self::Kept
        } else if list.full() {
            Self::Full
        } else {
            Self::Add
        })
    }

    /// Paints the star in the corner of a GIF's `picture`, and whether it
    /// was clicked. Always there once it is set, else with the pointer or
    /// the keyboard on the GIF.
    pub fn show(self, ui: &mut Ui, picture: Rect, gif: &Gif, id: egui::Id) -> bool {
        let r = Rect::from_min_size(
            pos2(picture.right() - GAP - 28.0, picture.top() + GAP),
            Vec2::splat(28.0),
        );
        // Full, still in the focus order, so the reason can be read.
        let sense = if self == Self::Full {
            Sense::focusable_noninteractive()
        } else {
            Sense::click()
        };
        let resp = ui.interact(r, id.with("star"), sense);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                self != Self::Full,
                self == Self::Kept,
                texts::gif_star_label(&label(gif)),
            )
        });
        let reason = gelabber_i18n::auth::error_gif_favourites_full();
        if self == Self::Full {
            resp.ctx
                .accesskit_node_builder(resp.id, |node| node.set_description(reason));
        }
        let focused = resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx());
        if self != Self::Kept && !focused && !ui.rect_contains_pointer(picture) {
            return false;
        }
        ui.painter().rect_filled(
            r,
            corner(Theme::of(ui.ctx()).radius.sm),
            Color32::from_black_alpha(166),
        );
        let color = match self {
            Self::Add => Color32::WHITE,
            Self::Kept => Color32::from_rgb(0xff, 0xd2, 0x4a),
            Self::Full => Color32::from_white_alpha(140),
        };
        if self == Self::Kept {
            fill_star(ui.painter(), r, color);
        }
        icons::paint_centered(ui.painter(), Icon::Star, r, 16.0, color);
        if focused {
            crate::widgets::focus_ring_edge(ui.painter(), r, 5.0, &Theme::of(ui.ctx()));
        }
        if self == Self::Full {
            Tooltip::new(reason).on_hover_or_focus(&resp, Side::Above);
            return false;
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        Tooltip::new(if self == Self::Kept {
            texts::gif_unstar()
        } else {
            texts::gif_star()
        })
        .on_hover(&resp, Side::Above);
        resp.clicked()
    }
}

/// The inside of [`Icon::Star`], 16px in the middle of `r`: the icons are
/// outlines. The points are the icon's.
fn fill_star(painter: &egui::Painter, r: Rect, color: Color32) {
    const POINTS: [(f32, f32); 10] = [
        (12.0, 3.0),
        (14.8, 8.7),
        (21.0, 9.6),
        (16.5, 14.0),
        (17.6, 20.2),
        (12.0, 17.3),
        (6.4, 20.2),
        (7.5, 14.0),
        (3.0, 9.6),
        (9.2, 8.7),
    ];
    let at = |(x, y): (f32, f32)| r.center() + vec2(x - 12.0, y - 12.0) * (16.0 / 24.0);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(at((12.0, 12.0)), color);
    for point in POINTS {
        mesh.colored_vertex(at(point), color);
    }
    let n = POINTS.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(mesh);
}

/// What names a GIF (`gifLabel`).
pub fn label(gif: &Gif) -> String {
    if gif.title.is_empty() {
        "GIF".to_owned()
    } else {
        texts::attachment_gif_title(&gif.title)
    }
}

/// One GIF through the server's relay, filling `r` (`GifImage`). Not
/// playing it shows the first frame; without one, or when it does not load
/// (Klipy removed it), the word "GIF".
pub fn paint_picture(
    ui: &Ui,
    images: &Images,
    gif: &Gif,
    r: Rect,
    radius: f32,
    playing: bool,
    tint: Color32,
) {
    let c = Theme::of(ui.ctx()).c;
    ui.painter().rect_filled(r, corner(radius), c.panel);
    let src = if playing {
        Some(gif.url.as_str())
    } else {
        gif.still.as_deref()
    };
    let state = src.map(|src| {
        let url = images.client().http().gif_media_url(src);
        images.frame(ui.ctx(), &url, playing, Fit::Inline)
    });
    match state {
        Some(ImageState::Ready(t)) => {
            ui.painter().add(
                egui::epaint::RectShape::filled(r, corner(radius), tint)
                    .with_texture(t.id(), cover_uv(t.resolution_vec2(), r.size())),
            );
        }
        Some(ImageState::Loading) => {}
        Some(ImageState::Failed) | None => {
            let block = Block::single(ui, "GIF", crate::text::UI, c.muted);
            block.paint(ui.painter(), r.center() - block.size() / 2.0);
        }
    }
}

/// Whether a GIF under `resp` plays: on its own
/// ([`crate::theme::motion::autoplay`]), else only under the pointer or the
/// focus.
fn plays(ui: &Ui, resp: &egui::Response) -> bool {
    crate::theme::motion::autoplay(ui.ctx()) || resp.hovered() || resp.has_focus()
}

/// What a click in a grid asks for.
enum Asked {
    Pick(Gif),
    /// Keep the GIF (`true`) or let the favourite go.
    Star(Gif, bool),
}

/// GIFs in as many columns as the width takes, two at least; `section`
/// tells the grids apart.
fn grid(
    ui: &mut Ui,
    images: &Images,
    section: &str,
    gifs: &[Gif],
    favourites: Option<&GifFavourites>,
) -> Option<Asked> {
    let width = ui.available_width();
    let cols = (((width + GAP) / (TILE_W + GAP)).floor() as usize).max(2);
    let tile = vec2((width - (cols as f32 - 1.0) * GAP) / cols as f32, TILE_H);
    let rows = gifs.len().div_ceil(cols) as f32;
    let height = (rows * (TILE_H + GAP) - GAP).max(0.0);
    let (grid, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut asked = None;
    for (i, gif) in gifs.iter().enumerate() {
        let at = vec2(
            (i % cols) as f32 * (tile.x + GAP),
            (i / cols) as f32 * (TILE_H + GAP),
        );
        let r = Rect::from_min_size(grid.min + at, tile);
        if !ui.is_rect_visible(r) {
            continue;
        }
        let id = egui::Id::unique(("gelabber-gif", section, i));
        let resp = ui.interact(r, id, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label(gif)));
        let tint = if resp.hovered() {
            Color32::WHITE
        } else {
            Color32::from_gray(235)
        };
        let radius = Theme::of(ui.ctx()).radius.sm;
        paint_picture(ui, images, gif, r, radius, plays(ui, &resp), tint);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if !gif.title.is_empty() {
            Tooltip::new(&gif.title).on_hover(&resp, Side::Above);
        }
        if resp.clicked() {
            asked = Some(Asked::Pick(gif.clone()));
        }
        if let Some(star) = Star::of(favourites, gif)
            && star.show(ui, r, gif, id)
        {
            asked = Some(Asked::Star(gif.clone(), star == Star::Add));
        }
    }
    asked
}

fn heading(ui: &mut Ui, text: &str) {
    let color = Theme::of(ui.ctx()).c.muted;
    let resp = crate::text::label(ui, text, crate::text::META, color);
    crate::widgets::announce(&resp, egui::Role::Heading, text);
}

/// The tiles that help to browse, all in a row or four. The word is the search it
/// runs: a fixed list costs none of the provider's quota until one is
/// clicked.
fn topics(ui: &mut Ui) -> Option<&'static str> {
    let words = [
        texts::gif_topic_hello(),
        texts::gif_topic_lol(),
        texts::gif_topic_love(),
        texts::gif_topic_yes(),
        texts::gif_topic_no(),
        texts::gif_topic_thanks(),
        texts::gif_topic_party(),
        texts::gif_topic_sad(),
    ];
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let cols = if width >= 8.0 * (TOPIC_W + GAP) { 8 } else { 4 };
    let tile = vec2((width - (cols as f32 - 1.0) * GAP) / cols as f32, 32.0);
    let rows = words.len().div_ceil(cols) as f32;
    let size = vec2(width, rows * (tile.y + GAP) - GAP);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut chosen = None;
    for (i, word) in words.into_iter().enumerate() {
        let at = vec2(
            (i % cols) as f32 * (tile.x + GAP),
            (i / cols) as f32 * (tile.y + GAP),
        );
        let r = Rect::from_min_size(area.min + at, tile);
        let resp = ui.interact(
            r,
            egui::Id::unique(("gelabber-gif-topic", i)),
            Sense::click(),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, word));
        let fill = if resp.hovered() { c.hover } else { c.surface };
        ui.painter().rect_filled(r, corner(theme.radius.sm), fill);
        let block = Block::single(ui, word, crate::text::UI, c.text);
        block.paint(ui.painter(), r.center() - block.size() / 2.0);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), r, theme.radius.sm, &theme);
        }
        if resp.clicked() {
            chosen = Some(word);
        }
    }
    chosen
}

/// The picker in `area` on a surface in `ground`; what was chosen.
pub fn body(
    ui: &mut Ui,
    area: Rect,
    ground: Color32,
    client: &Client,
    images: &Images,
    state: &mut GifState,
) -> Option<PickedGif> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let now = ui.input(|i| i.time);
    let wanted = state.input.trim().to_owned();
    if state.query.as_deref() != Some(wanted.as_str()) {
        // Only typing waits: a topic and the emptied field answer at once.
        if state.query.is_none() || wanted.is_empty() || now - state.changed_at >= DEBOUNCE {
            state.query = Some(wanted.clone());
            state.gifs.clear();
            state.next = None;
            state.error = None;
            state.more = false;
            state.request = Some(fetch(client, &wanted, None));
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(DEBOUNCE));
        }
    }
    if let Some(result) = poll(&mut state.request) {
        match result {
            Ok(page) => {
                state.gifs.extend(page.gifs);
                state.next = page.next_page;
                state.error = None;
            }
            Err(e) => state.error = Some(e),
        }
        state.more = false;
    }
    let kept = client.with_state(|s| s.gif_favourites.clone());

    // The search, and whose GIFs they are, which the provider asks for.
    let line = Rect::from_min_size(area.min, vec2(area.width(), LINE));
    let by = Block::single(
        ui,
        "Powered by KLIPY", // i18n-ok: the provider's attribution
        crate::text::TIME,
        c.muted,
    );
    let by_left = line.right() - 4.0 - by.width();
    by.paint(
        ui.painter(),
        pos2(by_left, line.center().y - by.height() / 2.0),
    );
    let input_id = egui::Id::unique("gelabber-gif-search");
    let before = state.input.clone();
    super::emoji::search_field(
        ui,
        line.with_max_x(by_left - 12.0),
        input_id,
        &mut state.input,
        (texts::gif_search(), "Search KLIPY"), // i18n-ok: the provider's words
        SEARCH_MAX,
    );
    if state.input != before {
        state.changed_at = now;
    }
    if !state.mounted {
        state.mounted = true;
        ui.memory_mut(|m| m.request_focus(input_id));
        // A star set on another device shows with the next look.
        client.load_gif_favourites();
    }

    let query = state.query.clone().unwrap_or_default();
    let view = area.with_min_y((line.bottom() + LINE_GAP).min(area.bottom()));
    let scroller = egui::ScrollArea::vertical()
        // Another search starts at its first GIF.
        .id_salt(("gelabber-gif-grid", &query))
        .max_height(view.height())
        .auto_shrink(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    let mut asked = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view));
    scroll::soft(&mut child, scroller, ground, 0.0, |ui| {
        ui.set_width(area.width());
        ui.spacing_mut().item_spacing.y = GAP;
        if query.is_empty() {
            let list = kept.as_ref().map_or(&[][..], |list| &list.gifs);
            if !list.is_empty() {
                let count = if state.all_favourites {
                    list.len()
                } else {
                    list.len().min(FAVOURITES_SHOWN)
                };
                heading(ui, texts::gif_favourites());
                asked = grid(ui, images, "kept", &list[..count], kept.as_ref());
                if list.len() > FAVOURITES_SHOWN {
                    let label = if state.all_favourites {
                        texts::gif_fewer_favourites().to_owned()
                    } else {
                        texts::gif_all_favourites(list.len() as u64)
                    };
                    if more_button(ui, &label) {
                        state.all_favourites = !state.all_favourites;
                    }
                }
                ui.add_space(GAP);
            }
            if let Some(topic) = topics(ui) {
                state.input = topic.to_owned();
                state.changed_at = f64::NEG_INFINITY;
                // The tile goes with the search it starts.
                ui.memory_mut(|m| m.request_focus(input_id));
            }
            ui.add_space(GAP);
        }
        let found = grid(ui, images, "found", &state.gifs, kept.as_ref());
        asked = found.or(asked.take());
        if let Some(status) = status(state) {
            said(ui, &status);
        }
        if state.error.is_some() && state.gifs.is_empty() {
            if more_button(ui, common::try_again()) {
                state.error = None;
                state.request = Some(fetch(client, &query, None));
            }
        } else if let Some(page) = state.next {
            let label = if state.more {
                texts::gif_loading_more()
            } else {
                texts::gif_more()
            };
            if more_button(ui, label) && !state.more {
                state.more = true;
                state.request = Some(fetch(client, &query, Some(page)));
            }
        }
    });
    match asked {
        Some(Asked::Pick(gif)) => Some(PickedGif {
            pick: GifPick {
                slug: gif.slug.clone(),
                query: state.query.clone().unwrap_or_default(),
            },
            gif,
        }),
        Some(Asked::Star(gif, keep)) => {
            client.star_gif(&gif, keep);
            None
        }
        None => None,
    }
}

/// What the grid cannot show, in the middle of its width.
fn said(ui: &mut Ui, text: &str) {
    let block = Block::single(ui, text, crate::text::UI, Theme::of(ui.ctx()).c.muted);
    let size = vec2(ui.available_width(), block.height() + 16.0);
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    block.paint(ui.painter(), r.center() - block.size() / 2.0);
    crate::widgets::announce(&resp, egui::Role::Status, text);
}

/// A quiet button in the middle of the grid's width.
fn more_button(ui: &mut Ui, label: &str) -> bool {
    ui.vertical_centered(|ui| {
        ui.add(crate::widgets::Button::new(label).small().ghost())
            .clicked()
    })
    .inner
}

#[cfg(test)]
pub(super) mod tests {
    /// A GIF without a title, as the picker gives it to the composer.
    pub fn picked() -> super::PickedGif {
        serde_json::from_value(serde_json::json!({
            "slug": "katze", "query": "",
            "gif": {
                "provider": "klipy", "slug": "katze", "width": 200, "height": 150,
                "url": "https://static.klipy.com/katze.gif"
            }
        }))
        .unwrap()
    }
}
