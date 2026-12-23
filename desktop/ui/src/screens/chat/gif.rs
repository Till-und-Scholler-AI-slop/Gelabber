//! The GIF picker (components/GifPicker.tsx in a wide `Modal`): the
//! account's favourites, topics and trending GIFs, a search after 550ms of
//! typing, three columns of 150×112 tiles, "Weitere GIFs anzeigen" and the
//! KLIPY attribution. And the star a GIF has here and in a message.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, TextBuffer, Ui, Vec2, pos2, vec2};
use gelabber_client::{ApiError, Client, Gif, GifFavourites, GifPage, GifPick, PickedGif};
use gelabber_i18n::{chat as texts, common};

use crate::icons::{self, Icon};
use crate::images::{Fit, ImageState, Images, cover_uv};
use crate::task::{Pending, poll};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Modal, ModalWidth};

const DEBOUNCE: f64 = 0.55;
const LABEL: TextStyle = TextStyle::new(14.0, 500.0, 20.0 / 14.0);
const INPUT: TextStyle = TextStyle::new(14.0, 400.0, 1.5);
const SMALL: TextStyle = TextStyle::new(12.0, 400.0, 16.0 / 12.0);
const TILE_H: f32 = 112.0;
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

fn status(state: &GifState) -> String {
    if state.request.is_some() && !state.more {
        return texts::gif_loading().into();
    }
    if let Some(error) = &state.error {
        return match error.code() {
            "rate_limited" | "upstream_quota" | "upstream_unavailable" => {
                crate::rules::error_message(error.code()).to_owned()
            }
            _ if state.gifs.is_empty() => texts::gif_failed().into(),
            _ => texts::gif_more_failed().into(),
        };
    }
    let query = state.query.clone().unwrap_or_default();
    match (state.gifs.len(), query.is_empty()) {
        (0, _) => texts::gif_none().into(),
        (n, true) => texts::gif_trending(n as u64),
        (n, false) => texts::gif_found(n as u64, &query),
    }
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
        ui.painter()
            .rect_filled(r, corner(5.0), Color32::from_black_alpha(166));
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
            let block = Block::single(
                ui,
                "GIF",
                TextStyle::new(13.0, 700.0, 1.5).tracking(0.04),
                c.muted,
            );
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

/// Three columns of GIFs; `section` tells the grids apart.
fn grid(
    ui: &mut Ui,
    images: &Images,
    section: &str,
    gifs: &[Gif],
    favourites: Option<&GifFavourites>,
) -> Option<Asked> {
    let width = ui.available_width();
    let tile = vec2((width - 2.0 * GAP) / 3.0, TILE_H);
    let rows = gifs.len().div_ceil(3) as f32;
    let height = (rows * (TILE_H + GAP) - GAP).max(0.0);
    let (grid, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut asked = None;
    for (i, gif) in gifs.iter().enumerate() {
        let at = vec2(
            (i % 3) as f32 * (tile.x + GAP),
            (i / 3) as f32 * (TILE_H + GAP),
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
        paint_picture(ui, images, gif, r, 7.0, plays(ui, &resp), tint);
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
    let color = Theme::of(ui.ctx()).c.text;
    let resp = crate::text::label(ui, text, TextStyle::new(13.0, 600.0, 1.5), color);
    crate::widgets::announce(&resp, egui::Role::Heading, text);
}

/// The tiles that help to browse, four in a row. The word is the search it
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
    let tile = vec2((ui.available_width() - 3.0 * GAP) / 4.0, 44.0);
    let size = vec2(ui.available_width(), 2.0 * tile.y + GAP);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut chosen = None;
    for (i, word) in words.into_iter().enumerate() {
        let at = vec2(
            (i % 4) as f32 * (tile.x + GAP),
            (i / 4) as f32 * (tile.y + GAP),
        );
        let r = Rect::from_min_size(area.min + at, tile);
        let resp = ui.interact(
            r,
            egui::Id::unique(("gelabber-gif-topic", i)),
            Sense::click(),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, word));
        let fill = if resp.hovered() { c.hover } else { c.surface };
        ui.painter().rect_filled(r, corner(7.0), fill);
        let block = Block::single(ui, word, TextStyle::new(14.0, 600.0, 1.5), c.text);
        block.paint(ui.painter(), r.center() - block.size() / 2.0);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), r, 7.0, &theme);
        }
        if resp.clicked() {
            chosen = Some(word);
        }
    }
    chosen
}

/// Shows the picker; `Some(Some(picked))` chosen, `Some(None)` closed.
pub fn show(
    ctx: &egui::Context,
    client: &Client,
    images: &Images,
    state: &mut GifState,
) -> Option<Option<PickedGif>> {
    let theme = Theme::of(ctx);
    let c = theme.c;
    let now = ctx.input(|i| i.time);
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
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(DEBOUNCE));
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
    let mut asked = None;
    let output = Modal::new("gif-picker", texts::composer_send_gif())
        .width(ModalWidth::Wide)
        .show(
            ctx,
            |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 12.0;
                crate::text::label(ui, texts::gif_search(), LABEL, c.text);
                let input_id = egui::Id::unique("gelabber-gif-search");
                let (r, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
                let focused = ui.memory(|m| m.has_focus(input_id));
                crate::widgets::field_box(ui.painter(), r, &theme, focused, false);
                let color = c.text;
                let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _w: f32| {
                    let mut job = crate::text::job(buf.as_str(), INPUT, color, None);
                    job.keep_trailing_whitespace = true;
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let before = state.input.clone();
                ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(1.0)), |ui| {
                    egui::TextEdit::singleline(&mut state.input)
                        .id(input_id)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(8)))
                        .desired_width(r.width() - 2.0)
                        .char_limit(SEARCH_MAX)
                        .layouter(&mut layouter)
                        .show(ui)
                        .response
                        .response
                        // The label above names the field (`<label for>`).
                        .accessible_name(texts::gif_search())
                });
                if state.input.is_empty() {
                    Block::single(ui, "Search KLIPY", INPUT, c.subtle) // i18n-ok
                        .paint(ui.painter(), pos2(r.left() + 9.0, r.top() + 9.0));
                }
                if state.input != before {
                    state.changed_at = now;
                }
                if !state.mounted {
                    state.mounted = true;
                    ui.memory_mut(|m| m.request_focus(input_id));
                    // A star set on another device shows with the next look.
                    client.load_gif_favourites();
                }
                crate::text::label(ui, &status(state), SMALL, c.muted);
                if state.error.is_some()
                    && state.gifs.is_empty()
                    && retry_button(ui, width, common::try_again())
                {
                    let q = state.query.clone().unwrap_or_default();
                    state.error = None;
                    state.request = Some(fetch(client, &q, None));
                }
                let query = state.query.clone().unwrap_or_default();
                egui::ScrollArea::vertical()
                    .id_salt("gelabber-gif-grid")
                    .max_height((ctx.content_rect().height() * 0.5).floor())
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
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
                                    if retry_button(ui, width, &label) {
                                        state.all_favourites = !state.all_favourites;
                                    }
                                }
                                ui.add_space(10.0);
                            }
                            heading(ui, texts::gif_topics());
                            if let Some(topic) = topics(ui) {
                                state.input = topic.to_owned();
                                state.changed_at = f64::NEG_INFINITY;
                                // The tile goes with the search it starts.
                                ui.memory_mut(|m| m.request_focus(input_id));
                            }
                            ui.add_space(10.0);
                            heading(ui, texts::gif_trending_title());
                        }
                        let found = grid(ui, images, "found", &state.gifs, kept.as_ref());
                        asked = found.or(asked.take());
                    });
                if let Some(page) = state.next {
                    let label = if state.more {
                        texts::gif_loading_more()
                    } else {
                        texts::gif_more()
                    };
                    if retry_button(ui, width, label) && !state.more {
                        let q = state.query.clone().unwrap_or_default();
                        state.more = true;
                        state.request = Some(fetch(client, &q, Some(page)));
                    }
                }
                let note = Block::single(
                    ui,
                    "Powered by KLIPY", // i18n-ok: the provider's attribution
                    TextStyle::new(11.0, 400.0, 1.5),
                    c.muted,
                );
                let (r, _) = ui.allocate_exact_size(vec2(width, note.height()), Sense::hover());
                note.paint(ui.painter(), pos2(r.right() - note.width(), r.top()));
            },
            None,
        );
    match asked {
        Some(Asked::Pick(gif)) => {
            return Some(Some(PickedGif {
                pick: GifPick {
                    slug: gif.slug.clone(),
                    query: state.query.clone().unwrap_or_default(),
                },
                gif,
            }));
        }
        Some(Asked::Star(gif, keep)) => client.star_gif(&gif, keep),
        None => {}
    }
    output.close_requested.then_some(None)
}

fn retry_button(ui: &mut Ui, width: f32, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, label, TextStyle::new(14.0, 400.0, 20.0 / 14.0), c.text);
    let (r, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    ui.painter().rect(
        r,
        corner(4.0),
        Color32::TRANSPARENT,
        Stroke::new(1.0, c.text),
        StrokeKind::Inside,
    );
    block.paint(
        ui.painter(),
        pos2(r.center().x - block.width() / 2.0, r.top() + 9.0),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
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
