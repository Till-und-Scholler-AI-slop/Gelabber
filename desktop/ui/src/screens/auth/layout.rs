//! The front-door frame (pages/AuthLayout.tsx, auth.css): the dimmed
//! Living Room artwork, the app icon with the wordmark over one centred
//! card, the legal links and the language switch under it, and the pieces
//! every card uses (heading, lead, links).

use egui::epaint::{Mesh, RectShape, Vertex, WHITE_UV};
use egui::{
    Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    pos2,
};

use gelabber_client::{Http, LegalPageKind, PublicPages};
use gelabber_i18n::{Locale, app as texts, auth, language};

use crate::app::{AppCtx, SessionStatus};
use crate::app_icon;
use crate::icons::Icon;
use crate::images;
use crate::screens::settings::prefs;
use crate::text::{self, Block, Rich, TextStyle};
use crate::theme::{Theme, corner, motion as times, space};
use crate::widgets::field::layout_unit;
use crate::widgets::{Link, external, link, menu, motion};

/// `.lr-auth-card h1`: `--lr-type-page`, letter-spacing −0.03em.
pub const HEADING: TextStyle = text::PAGE;

/// The page: artwork, brand and a card whose content `card` lays out in a
/// 318px column (the card's padding is 32px, its border 1px), and under
/// it the links to the legal pages the instance published and the
/// language menu. Signed out the menu changes this device's language (and
/// a new account takes it), and beside it is the way to another address;
/// signed in, as on a mailed link, it changes the account's, like the
/// "Sprache" setting.
pub fn frame(ui: &mut Ui, app: &mut AppCtx, id: &str, card: impl FnOnce(&mut Ui, &mut AppCtx)) {
    // Decoded only where it shows.
    let artwork = wide(ui.ctx()).then(|| bundled_artwork(ui.ctx())).flatten();
    let legal = app
        .public_pages
        .as_ref()
        .map(|pages| legal_links(pages, app.client.http()))
        .unwrap_or_default();
    let signed_in = matches!(app.session.status, SessionStatus::Authenticated(_));
    let around = Around {
        brand_link: true,
        change_address: !signed_in,
        legal: &legal,
    };
    let response = page(ui, id, artwork.as_ref(), around, |ui| card(ui, app));
    if response.brand {
        app.nav.navigate("/");
    }
    if response.change_address {
        crate::setup::switch_server(ui.ctx());
    }
    if let Some(locale) = response.language {
        if signed_in {
            crate::screens::settings::appearance::choose_language(ui.ctx(), app.client, locale);
        } else {
            prefs::show_locale(ui.ctx(), locale);
        }
    }
}

/// What stands around the card.
#[derive(Clone, Copy, Debug, Default)]
pub struct Around<'a> {
    /// The brand is a link to "/".
    pub brand_link: bool,
    /// "Adresse wechseln" beside the language.
    pub change_address: bool,
    /// The published pages (label, absolute URL), opened in the browser.
    pub legal: &'a [(&'a str, String)],
}

/// What was clicked around the card.
#[derive(Debug, Default)]
pub struct PageResponse {
    /// The brand (only with [`Around::brand_link`]).
    pub brand: bool,
    /// "Adresse wechseln" (only with [`Around::change_address`]).
    pub change_address: bool,
    /// A language chosen in the menu under the card, other than the shown
    /// one.
    pub language: Option<Locale>,
}

/// The published legal pages as (label, absolute URL), in the interface's
/// language where the page has one (AuthLayout.tsx `LegalLinks`).
pub fn legal_links(pages: &PublicPages, http: &Http) -> Vec<(&'static str, String)> {
    let locale = gelabber_i18n::get();
    pages
        .legal
        .iter()
        .filter_map(|(kind, page)| {
            let label = match kind {
                LegalPageKind::Imprint => auth::legal_imprint(),
                LegalPageKind::Privacy => auth::legal_privacy(),
                LegalPageKind::Terms => auth::legal_terms(),
            };
            Some((label, http.url(page.path(locale)?)))
        })
        .collect()
}

/// The address of a published legal page, in the interface's language
/// where the page has one.
pub fn legal_page(app: &AppCtx, kind: LegalPageKind) -> Option<String> {
    let pages = app.public_pages.as_ref()?;
    let (_, page) = pages.legal.iter().find(|(k, _)| *k == kind)?;
    Some(app.client.http().url(page.path(gelabber_i18n::get())?))
}

/// Whether the window is wide enough for the artwork (auth.css `@media
/// (min-width: 800px)`).
pub fn wide(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() >= 800.0
}

/// The app's own copy of the approved artwork, the WebP the web's sign-in
/// pages draw (public/images/living-room/community-banner.webp): the
/// setup screen has no server to load it from.
const BUNDLED_ARTWORK: &[u8] = include_bytes!("../../../assets/images/community-banner.webp");

/// The bundled artwork, decoded once per window on the image worker:
/// `None` until it arrives, and the page shows its colour and vignette
/// meanwhile, as the browser does before the WebP loaded. Decoding it in
/// the frame held up the first page (GEL-498).
pub fn bundled_artwork(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    images::bundled_async(ctx, "community-banner", BUNDLED_ARTWORK)
}

/// The sizes of the page: the full ones, and tighter ones where the form
/// would not fit a window of `height` otherwise. A very low window has no
/// room for the brand either.
struct Room {
    /// Above the column and below it.
    outer: f32,
    /// Between the brand, the card and the links.
    gap: f32,
    /// Inside the card, without its border.
    card: f32,
    brand: bool,
}

impl Room {
    fn of(height: f32) -> Self {
        if height >= 800.0 {
            Self {
                outer: space::S8,
                gap: space::S6,
                card: space::S8,
                brand: true,
            }
        } else {
            Self {
                outer: space::S4,
                gap: space::S4,
                card: space::S6,
                brand: height >= 420.0,
            }
        }
    }
}

/// The measured column of a page: the brand, the card and the links.
#[derive(Clone, Copy)]
struct Column {
    height: f32,
    card: f32,
}

/// [`frame`] without an app: `artwork` behind it on wide screens, and
/// `around` the card what the page offers besides it. The caller acts on
/// what was clicked.
pub fn page(
    ui: &mut Ui,
    id: &str,
    artwork: Option<&egui::TextureHandle>,
    around: Around<'_>,
    card: impl FnOnce(&mut Ui),
) -> PageResponse {
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    if wide(&ctx) {
        backdrop(ui, artwork, screen);
    }

    let height_id = Id::unique(("gelabber-auth-column", id));
    let known: Option<Column> = ctx.data(|d| d.get_temp(height_id));
    let column_h = known.map_or(0.0, |column| column.height);
    let padding_x = space::S4;
    let width = (screen.width() - 2.0 * padding_x).min(384.0);
    // `.auth-layout`'s `min-height: 100dvh`, then the call bar's room
    // below it (`#app-content`'s padding).
    let room = Room::of(screen.height());
    let layout_h = (column_h + 2.0 * room.outer).max(screen.height());
    let page_h = layout_h + crate::screens::media_space(&ctx);
    let mut response = PageResponse::default();

    egui::ScrollArea::vertical()
        .id_salt(("auth-page", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (page, _) =
                ui.allocate_exact_size(Vec2::new(screen.width(), page_h), Sense::hover());
            let place = ((layout_h - 2.0 * room.outer - column_h) / 2.0).max(0.0);
            // Another card, or more in it: the column glides to its new
            // height. The contents are laid out for the end.
            let mut shown = Rect::from_min_size(pos2(0.0, place), Vec2::new(width, column_h));
            if known.is_some() {
                shown = motion::moved_rect(&ctx, "gelabber-auth-column", shown, times::PANEL);
            }
            let to_go = shown.height() - column_h;
            let top = page.top() + room.outer + shown.top();
            let left = page.left() + (page.width() - width) / 2.0;

            let mut y = top;
            if room.brand {
                let brand = brand_row(ui, pos2(left, top), width);
                if around.brand_link {
                    let id = Id::unique("gelabber-auth-brand");
                    response.brand = Link::interact(ui, brand, id, "Gelabber").clicked();
                }
                y = brand.bottom() + room.gap;
            }
            let end = known.filter(|_| to_go != 0.0).map(|c| c.card + to_go);
            let (card_rect, card_h) = card_box(ui, pos2(left, y), width, room.card, end, card);
            let meta_top = card_rect.bottom() + room.gap;
            let meta_h = meta_row(ui, around, pos2(left, meta_top), width, &mut response);
            let measured = y + card_h + room.gap + meta_h - top;
            // Half a pixel, as the modal's: the 1/64 px layout units round
            // by where the column starts, so a column centred by its own
            // height can measure 1/32 px apart every other frame.
            if (measured - column_h).abs() > 0.5 {
                let column = Column {
                    height: measured,
                    card: card_h,
                };
                ctx.data_mut(|d| d.insert_temp(height_id, column));
                ctx.request_discard("auth column height"); // i18n-ok
            }
        });
    response
}

/// The icon and "Gelabber", centred over a column of `width`.
fn brand_row(ui: &mut Ui, min: Pos2, width: f32) -> Rect {
    let theme = Theme::of(ui.ctx());
    let text = Block::single(ui, "Gelabber", HEADING, theme.c.text);
    let size = Vec2::new(40.0 + 10.0 + text.width(), 40.0);
    let brand = Rect::from_min_size(pos2(min.x + (width - size.x) / 2.0, min.y), size);
    let icon = Rect::from_min_size(brand.min, Vec2::splat(40.0));
    app_icon::paint(ui, icon, corner(theme.radius.sm));
    let at = pos2(brand.left() + 50.0, brand.center().y - text.height() / 2.0);
    text.paint(ui.painter(), at);
    brand
}

/// The height of a link or button under the card.
const META_ROW: f32 = 28.0;

/// Under the card from `min`: the legal links, the way to another address
/// and the language menu, in centred lines that wrap within `width`. They
/// are muted, the links underlined, in the text colour on hover. Returns
/// its height.
fn meta_row(
    ui: &mut Ui,
    around: Around<'_>,
    min: Pos2,
    width: f32,
    response: &mut PageResponse,
) -> f32 {
    const GAP_X: f32 = 18.0;
    let theme = Theme::of(ui.ctx());
    let legal = around.legal;
    let single = |ui: &Ui, label: &str| Block::single(ui, label, text::META, theme.c.muted).width();
    // Each legal link opens the browser: its mark after it (GEL-270).
    let mut widths: Vec<f32> = legal
        .iter()
        .map(|(label, _)| single(ui, label) + external::ROOM)
        .collect();
    let address = around.change_address.then(|| {
        widths.push(single(ui, texts::setup_title_switch()));
        widths.len() - 1
    });
    let language = language::option(gelabber_i18n::get());
    widths.push(single(ui, language) + LANGUAGE_MARK);
    // Flex wrap: as many pieces per line as fit.
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut line_w = 0.0;
    for (i, &piece_w) in widths.iter().enumerate() {
        let line = lines.last_mut().expect("one line");
        let w = if line.is_empty() {
            piece_w
        } else {
            line_w + GAP_X + piece_w
        };
        if !line.is_empty() && w > width {
            lines.push(vec![i]);
            line_w = piece_w;
        } else {
            line.push(i);
            line_w = w;
        }
    }
    let height = lines.len() as f32 * META_ROW;
    // `<nav aria-label="Rechtliches">` around the links.
    if !legal.is_empty() {
        let row = Rect::from_min_size(min, Vec2::new(width, height));
        let nav = ui.interact(row, Id::unique("gelabber-auth-legal"), Sense::hover());
        crate::widgets::announce(&nav, egui::Role::Navigation, auth::legal_label());
    }
    for (n, line) in lines.iter().enumerate() {
        let w = line.iter().map(|&i| widths[i]).sum::<f32>() + (line.len() - 1) as f32 * GAP_X;
        let mut x = min.x + (width - w) / 2.0;
        let y = min.y + n as f32 * META_ROW;
        for &i in line {
            let rect = Rect::from_min_size(pos2(x, y), Vec2::new(widths[i], META_ROW));
            x += widths[i] + GAP_X;
            if let Some((label, url)) = legal.get(i) {
                let id = Id::unique(("gelabber-auth-legal", i));
                let link = meta_link(ui, rect, id, label);
                let mid_y = rect.center().y;
                external::mark(ui.painter(), &link, rect.right(), mid_y, theme.c.muted);
                if link.clicked() {
                    crate::platform::open_link(ui.ctx(), url);
                }
            } else if address == Some(i) {
                let id = Id::unique("gelabber-auth-address");
                let link = meta_link(ui, rect, id, texts::setup_title_switch());
                response.change_address |= link.clicked();
            } else {
                response.language = language_menu(ui, rect, language);
            }
        }
    }
    height
}

/// A muted link in `rect`, its text on the line's middle.
fn meta_link(ui: &mut Ui, rect: Rect, id: Id, label: &str) -> egui::Response {
    let c = Theme::of(ui.ctx()).c;
    let response = Link::interact(ui, rect, id, label);
    let color = if response.hovered() { c.text } else { c.muted };
    let text = Block::single(ui, label, text::META, color);
    let top = rect.center().y - text.height() / 2.0;
    text.paint(ui.painter(), pos2(rect.left(), top));
    link::underline(
        ui.painter(),
        text::META,
        top,
        rect.left(),
        rect.left() + text.width(),
        color,
    );
    response
}

/// The chevron after the language, with its gap.
const LANGUAGE_MARK: f32 = 18.0;

/// The shown language in `rect`, a button that opens the menu with all of
/// them, each named in its own. The language chosen, unless it is the
/// shown one.
fn language_menu(ui: &mut Ui, rect: Rect, shown: &str) -> Option<Locale> {
    let theme = Theme::of(ui.ctx());
    let button = ui.interact(rect, Id::unique("gelabber-auth-language"), Sense::click());
    button.widget_info(|| {
        let name = format!("{}: {shown}", language::section_title());
        egui::WidgetInfo::labeled(egui::Role::Button, true, name)
    });
    if button.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if button.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    let color = if button.hovered() {
        theme.c.text
    } else {
        theme.c.muted
    };
    let text = Block::single(ui, shown, text::META, color);
    let mid = rect.center().y;
    text.paint(ui.painter(), pos2(rect.left(), mid - text.height() / 2.0));
    let mark = pos2(rect.left() + text.width() + 4.0, mid - 7.0);
    crate::icons::paint(ui.painter(), Icon::Chevron, mark, 14.0, color);
    let picked = menu(ui, &button, |ui| {
        let mut picked = None;
        for locale in Locale::ALL {
            let name = language::option(locale);
            let mark = (name == shown).then_some(Icon::Check);
            if menu::entry(ui, mark, name).clicked() {
                picked = Some(locale);
            }
        }
        picked
    });
    picked.filter(|locale| language::option(*locale) != shown)
}

/// `.lr-auth-card` with its top-left at `min`: the panel box (painted
/// under the content once its height is known) around `content`.
pub fn card_at(
    ui: &mut Ui,
    app: &mut AppCtx,
    min: Pos2,
    width: f32,
    content: impl FnOnce(&mut Ui, &mut AppCtx),
) -> Rect {
    card_box(ui, min, width, space::S8, None, |ui| content(ui, app)).0
}

/// [`card_at`] without an app, its content `pad` from the border. On the way
/// to another height it is `height` tall and cuts its content there. Its box,
/// and the height its content asks for.
fn card_box(
    ui: &mut Ui,
    min: Pos2,
    width: f32,
    pad: f32,
    height: Option<f32>,
    content: impl FnOnce(&mut Ui),
) -> (Rect, f32) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let background = ui.painter().add(Shape::Noop);
    let inner = Rect::from_min_size(
        min + Vec2::splat(1.0 + pad),
        Vec2::new(width - 2.0 - 2.0 * pad, f32::INFINITY),
    );
    let content_h = ui
        .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if let Some(height) = height {
                ui.shrink_clip_rect(Rect::from_min_size(min, Vec2::new(width, height)));
            }
            content(ui);
            ui.min_rect().height()
        })
        .inner;
    let full = content_h + 2.0 + 2.0 * pad;
    let rect = Rect::from_min_size(min, Vec2::new(width, height.unwrap_or(full)));
    ui.painter().set(
        background,
        RectShape::new(
            crate::widgets::snap(&ctx, rect),
            corner(theme.radius.lg),
            theme.c.panel,
            crate::widgets::line(&ctx, theme.c.border),
            StrokeKind::Inside,
        ),
    );
    (rect, full)
}

/// `.auth-layout::before/::after`: the artwork with `cover` at opacity
/// .18, under `radial-gradient(ellipse at center, transparent 30%, bg 95%)`.
fn backdrop(ui: &Ui, artwork: Option<&egui::TextureHandle>, screen: Rect) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    if let Some(texture) = artwork {
        let uv = images::cover_uv(texture.resolution_vec2(), screen.size());
        painter.image(texture.id(), screen, uv, Color32::from_white_alpha(46));
    }
    painter.add(vignette(screen, theme.c.bg));
}

/// The ellipse-at-centre gradient as a mesh: rings at the colour stops,
/// alpha linear in the normalised radius like the CSS gradient line.
fn vignette(rect: Rect, color: Color32) -> Shape {
    // `farthest-corner` with the aspect ratio of `closest-side`.
    let center = rect.center();
    let radii = rect.size() / 2.0 * std::f32::consts::SQRT_2;
    let stops: [(f32, f32); 3] = [(0.3, 0.0), (0.95, 1.0), (1.2, 1.0)];
    const SEGMENTS: usize = 256;
    let mut mesh = Mesh::default();
    for (t, alpha) in stops {
        let fill = color.gamma_multiply(alpha);
        for i in 0..SEGMENTS {
            let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let pos = center + Vec2::new(angle.cos() * radii.x, angle.sin() * radii.y) * t;
            mesh.vertices.push(Vertex {
                pos,
                uv: WHITE_UV,
                color: fill,
            });
        }
    }
    for ring in 0..stops.len() as u32 - 1 {
        let (a, b) = (ring * SEGMENTS as u32, (ring + 1) * SEGMENTS as u32);
        for i in 0..SEGMENTS as u32 {
            let j = (i + 1) % SEGMENTS as u32;
            mesh.add_triangle(a + i, a + j, b + i);
            mesh.add_triangle(a + j, b + j, b + i);
        }
    }
    Shape::mesh(mesh)
}

/// `.lr-auth-card h1`.
pub fn heading(ui: &mut Ui, title: &str) {
    let theme = Theme::of(ui.ctx());
    let block = Block::wrapped(ui, title, HEADING, theme.c.text, ui.available_width());
    show_block(ui, &block);
}

/// A heading that holds the focus when its page opens, so a screen reader
/// says it and the next Tab is the card's first control. Nothing of it
/// shows.
pub fn focused_heading(ui: &mut Ui, title: &str) {
    let id = Id::unique(("gelabber-focused-heading", title));
    let mount = crate::widgets::field::mounted(ui.ctx(), id.with("mount"));
    if let Some(anchor) = crate::app::focus_anchor(ui, id.with("focus"), ui.cursor().min, mount) {
        crate::widgets::announce(&anchor, egui::Role::Heading, title);
    }
    heading(ui, title);
}

/// An `.auth-link` in `.auth-actions`.
pub fn action_link(ui: &mut Ui, label: &str) -> bool {
    let style = text::BODY.weight(500.0);
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), style.line_px()),
        Sense::hover(),
    );
    let block = Block::single(ui, label, style, Color32::WHITE);
    let rect = Rect::from_min_size(row.min, Vec2::new(block.width(), row.height()));
    ui.put(rect, Link::new(label).style(style)).clicked()
}

/// `.auth-lead` (margin-top 4): muted body text.
pub fn lead(ui: &mut Ui, lead: &str) {
    lead_block(ui, lead);
}

/// A lead that is the card's message, with no form after it: read out as
/// a label too.
pub fn message_lead(ui: &mut Ui, message: &str) {
    let response = lead_block(ui, message);
    crate::widgets::announce(&response, egui::Role::Label, message);
}

fn lead_block(ui: &mut Ui, lead: &str) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    ui.add_space(space::S1);
    let block = Block::wrapped(ui, lead, text::BODY, theme.c.muted, ui.available_width());
    let size = Vec2::new(ui.available_width(), layout_unit(block.height()));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    block.paint(ui.painter(), rect.min);
    response
}

/// A lead sentence ending in a link ("Noch kein Konto? Registrieren");
/// true when the link was clicked.
pub fn lead_with_link(ui: &mut Ui, sentence: &str, link_label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    ui.add_space(space::S1);
    let link_style = text::BODY.weight(500.0);
    let rich = Rich::new(text::BODY)
        .push(&format!("{sentence} "), text::BODY, theme.c.muted)
        .push(link_label, link_style, theme.c.text)
        .wrap(ui.available_width());
    let block = rich.layout(ui);
    let top_left = ui.cursor().min;
    show_block(ui, &block);
    paragraph_link(ui, &block, top_left, 1, link_style, link_label)
}

/// Underline, hover and click for section `index` of a painted paragraph.
pub fn paragraph_link(
    ui: &mut Ui,
    block: &Block,
    top_left: Pos2,
    index: usize,
    style: TextStyle,
    label: &str,
) -> bool {
    let id = Id::unique(("gelabber-auth-link", label));
    Link::in_text(ui, block, top_left, index, style, id, label).is_some_and(|link| link.clicked())
}

/// A paragraph in the card at the cursor, its height in layout units.
pub fn show_block(ui: &mut Ui, block: &Block) {
    let size = Vec2::new(ui.available_width(), layout_unit(block.height()));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    block.paint(ui.painter(), rect.min);
}

/// A lead read out as it appears: why the page shows.
pub fn notice_lead(ui: &mut Ui, notice: &str) {
    let response = lead_block(ui, notice);
    crate::widgets::announce(&response, egui::Role::Status, notice);
}

/// A small link under a form.
pub fn recovery_link(ui: &mut Ui, label: &str) -> bool {
    small_links(ui, &[label]).is_some()
}

/// Small links under a form: on one line, the first left and the last
/// right, or under each other where they do not fit. The one clicked.
pub fn small_links(ui: &mut Ui, labels: &[&str]) -> Option<usize> {
    const ROW: f32 = 28.0;
    let style = text::META.weight(500.0);
    let width = ui.available_width();
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| Block::single(ui, label, style, Color32::WHITE).width())
        .collect();
    let gaps = labels.len().saturating_sub(1) as f32;
    let used: f32 = widths.iter().sum();
    let one_line = used + gaps * space::S4 <= width;
    let rows = if one_line { 1 } else { labels.len() };
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, ROW * rows as f32), Sense::hover());
    let gap = if one_line && gaps > 0.0 {
        (width - used) / gaps
    } else {
        0.0
    };
    let mut at = area.min;
    let mut clicked = None;
    for (i, (label, w)) in labels.iter().zip(widths).enumerate() {
        let rect = Rect::from_min_size(at, Vec2::new(w, ROW));
        if ui.put(rect, Link::new(label).style(style)).clicked() {
            clicked = Some(i);
        }
        at = if one_line {
            pos2(rect.right() + gap, at.y)
        } else {
            pos2(at.x, rect.bottom())
        };
    }
    clicked
}

/// A standalone link on its own line (`.auth-link self-start`).
pub fn link_line(ui: &mut Ui, label: &str) -> bool {
    links_line(ui, &[label]).is_some()
}

/// [`link_line`] with several links side by side, 24px apart (the
/// not-found page's `.auth-footer--actions`). Which one was clicked.
pub fn links_line(ui: &mut Ui, labels: &[&str]) -> Option<usize> {
    // One body line box; the links hug their text from the left.
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), text::BODY.line_px()),
        Sense::hover(),
    );
    let mut x = row.left();
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let block = Block::single(ui, label, text::BODY.weight(500.0), Color32::WHITE);
        let rect = Rect::from_min_size(pos2(x, row.top()), Vec2::new(block.width(), row.height()));
        if ui.put(rect, Link::new(label)).clicked() {
            clicked = Some(i);
        }
        x = rect.right() + space::S6;
    }
    clicked
}

/// `AppPlaceholder`: icon, wordmark and "Verbinde…" while the session is
/// being checked.
pub fn placeholder(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let theme = Theme::of(ui.ctx());
    let word = Block::single(ui, "Gelabber", HEADING, theme.c.text);
    let status = Block::single(ui, auth::layout_connecting(), text::UI, theme.c.muted);
    let total = 48.0 + 12.0 + word.height() + 12.0 + status.height();
    let top = screen.center().y - total / 2.0;
    let icon = Rect::from_min_size(pos2(screen.center().x - 24.0, top), Vec2::splat(48.0));
    app_icon::paint(ui, icon, CornerRadius::same(12));
    let y = top + 48.0 + 12.0;
    word.paint(
        ui.painter(),
        pos2(screen.center().x - word.width() / 2.0, y),
    );
    let y = y + word.height() + 12.0;
    status.paint(
        ui.painter(),
        pos2(screen.center().x - status.width() / 2.0, y),
    );
}

/// Google's standard colour "G" (the web's inline SVG in
/// components/ProviderButton.tsx), drawn untinted.
const GOOGLE_MARK: &[u8] = include_bytes!("../../../assets/images/google-g.svg");

/// The Google mark at `size` px, rasterised once per physical size.
fn google_mark(ctx: &egui::Context, size: f32) -> Option<egui::TextureHandle> {
    use resvg::{tiny_skia, usvg};
    let px = (size * ctx.pixels_per_point()).round().max(1.0) as u32;
    let id = Id::unique(("gelabber-google-mark", px));
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(texture);
    }
    let tree = usvg::Tree::from_data(
        GOOGLE_MARK,
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )
    .ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let scale = px as f32 / 48.0;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let image =
        egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data());
    let texture = ctx.load_texture(
        format!("google-mark-{px}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// `.auth-provider--google`: 500 14px/20px, letter-spacing 0.25px, in
/// Google's own colours (its font is not bundled; the app's stands in, as
/// on the web).
const GOOGLE_LABEL: TextStyle = text::BODY
    .weight(500.0)
    .line_height(20.0 / 14.0)
    .tracking(0.25 / 14.0);

/// What a provider button does, which its label says: "Über Google
/// anmelden" on /login, "Über Google registrieren" on /register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderAction {
    SignIn,
    SignUp,
}

/// `<ProviderButton>`: a full-width `size="lg"` button that leaves for the
/// provider. Google's keeps Google's light or dark button after the page's
/// tone on every theme; any other provider is a transparent secondary
/// button with its initial in a ring. `pending` swaps the label and keeps
/// the look (`aria-busy`); `disabled` fades it.
pub fn provider_button(
    ui: &mut Ui,
    provider: &gelabber_client::AuthProvider,
    action: ProviderAction,
    pending: Option<&str>,
    disabled: bool,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let google = provider.id == "google";
    let own_label;
    let label = match (pending, action) {
        (Some(label), _) => label,
        (None, ProviderAction::SignIn) if google => auth::oidc_sign_in_with_google(),
        (None, ProviderAction::SignUp) if google => auth::oidc_sign_up_with_google(),
        (None, ProviderAction::SignIn) => {
            own_label = auth::oidc_sign_in_with(&provider.name);
            &own_label
        }
        (None, ProviderAction::SignUp) => {
            own_label = auth::oidc_sign_up_with(&provider.name);
            &own_label
        }
    };
    let enabled = pending.is_none() && !disabled;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), crate::theme::control::LG),
        sense,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = enabled && response.hovered();
    // (fill, hover fill, border, text)
    let (fill, hover, border, ink) = if !google {
        (Color32::TRANSPARENT, c.hover, c.border_strong, c.text)
    } else if crate::theme::is_dark_tone(c.bg) {
        let (bg, ink) = (
            Color32::from_rgb(0x13, 0x13, 0x14),
            Color32::from_rgb(0xe3, 0xe3, 0xe3),
        );
        (
            bg,
            crate::theme::mix(bg, ink, 0.08),
            Color32::from_rgb(0x8e, 0x91, 0x8f),
            ink,
        )
    } else {
        let (bg, ink) = (Color32::WHITE, Color32::from_rgb(0x1f, 0x1f, 0x1f));
        (
            bg,
            crate::theme::mix(bg, ink, 0.08),
            Color32::from_rgb(0x74, 0x77, 0x75),
            ink,
        )
    };
    let fill = crate::widgets::eased(ui.ctx(), response.id.with("hover"), hovered, fill, hover);
    // `opacity: 0.6` over the card while another provider's flow runs.
    let faded = |color: Color32| {
        if disabled && pending.is_none() {
            color.gamma_multiply(0.6)
        } else {
            color
        }
    };
    let painter = ui.painter();
    let box_rect = crate::widgets::snap(ui.ctx(), rect);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, box_rect, theme.radius.sm, &theme);
    }
    painter.rect(
        box_rect,
        corner(theme.radius.sm),
        faded(fill),
        crate::widgets::line(ui.ctx(), faded(border)),
        StrokeKind::Inside,
    );
    let style = if google {
        GOOGLE_LABEL
    } else {
        text::BODY.weight(600.0)
    };
    let block = Block::single(ui, label, style, faded(ink));
    // `gap: 10px` for Google's mark, the button's 8px otherwise.
    let gap = if google { 10.0 } else { 8.0 };
    let content = 20.0 + gap + block.width();
    let left = (rect.center().x - content / 2.0).round();
    let mark = Rect::from_min_size(
        pos2(left, (rect.center().y - 10.0).round()),
        Vec2::splat(20.0),
    );
    if google {
        if let Some(texture) = google_mark(ui.ctx(), 20.0) {
            painter.image(
                texture.id(),
                mark,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                faded(Color32::WHITE),
            );
        }
    } else {
        // `.auth-provider__mark`: the initial in a 1.5px ring.
        painter.circle_stroke(mark.center(), 9.25, Stroke::new(1.5, faded(ink)));
        let initial: String = provider
            .name
            .chars()
            .next()
            .map(|ch| ch.to_uppercase().collect())
            .unwrap_or_default();
        let letter = Block::single(ui, &initial, text::glyph(11.0), faded(ink));
        letter.paint(painter, mark.center() - letter.size() / 2.0);
    }
    block.paint(
        painter,
        pos2(left + 20.0 + gap, rect.center().y - style.line_px() / 2.0),
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    } else if pending.is_some() && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Progress);
    }
    response
}

/// `.auth-divider`: "oder" between two hairlines, `--lr-type-meta`, muted,
/// 12px apart.
pub fn divider(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    let block = Block::single(ui, auth::oidc_or(), text::META, theme.c.muted);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), layout_unit(block.height())),
        Sense::hover(),
    );
    let left = rect.center().x - block.width() / 2.0;
    block.paint(ui.painter(), pos2(left, rect.top()));
    // The rules' 1px top borders, centred on the line box.
    let y = (rect.center().y - 0.5).round();
    let line = |from: f32, to: f32| {
        ui.painter().rect_filled(
            Rect::from_min_max(pos2(from, y), pos2(to, y + 1.0)),
            0.0,
            theme.c.border,
        );
    };
    line(rect.left(), left - space::S3);
    line(left + block.width() + space::S3, rect.right());
}

#[cfg(test)]
mod tests {
    use egui::{Sense, vec2};
    use egui_kittest::Harness;

    use super::{Around, Theme, page};

    /// Where the card's content starts on a page whose card holds a box of
    /// the given height.
    fn card(reduced: bool) -> Harness<'static, (f32, f32)> {
        let mut harness = Harness::builder()
            .with_size(vec2(480.0, 900.0))
            .with_step_dt(0.03)
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            })
            .build_ui_state(
                move |ui, (height, top): &mut (f32, f32)| {
                    crate::platform::motion::set_system(ui.ctx(), Some(reduced));
                    let id = format!("card-{height}");
                    page(ui, &id, None, Around::default(), |ui| {
                        *top = ui.cursor().top();
                        ui.allocate_exact_size(vec2(100.0, *height), Sense::hover());
                    });
                },
                (100.0, 0.0),
            );
        harness.run_steps(3);
        harness
    }

    #[test]
    fn a_taller_card_glides_to_its_place() {
        let mut harness = card(false);
        let start = harness.state().1;
        harness.state_mut().0 = 300.0;
        harness.run_steps(2);
        let middle = harness.state().1;
        harness.run_steps(12);
        let end = harness.state().1;
        assert!((start - end - 100.0).abs() < 1.0, "{start} to {end}");
        assert!(end < middle && middle < start, "{middle} on its way");
    }

    #[test]
    fn under_reduced_motion_the_card_is_there_at_once() {
        let mut harness = card(true);
        harness.state_mut().0 = 300.0;
        harness.step();
        let first = harness.state().1;
        harness.run_steps(12);
        assert_eq!(harness.state().1, first);
    }
}
