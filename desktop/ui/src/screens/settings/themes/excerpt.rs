//! A piece of the chat in a theme's own colours (GEL-911): on Darstellung,
//! where it shows the theme the pointer is on before it is chosen, over the
//! theme editor, and on a theme file in a chat.

use egui::{Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_i18n::{intl, themes as texts};

use crate::icons::{self, Icon};
use crate::screens::settings::prefs::{self, MessageDisplay};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Blend, Definition, Saturation, Theme, corner, motion, space};

/// From this width on the channel list stands beside the messages.
const WITH_LIST: f32 = 440.0;
const LIST: f32 = 152.0;
const PAD: f32 = space::S4;
const AVATAR: f32 = 32.0;
const COMPOSER: f32 = 36.0;

/// How tall the excerpt is in this window: two messages and the field to
/// write in, and one message where the window is low.
pub(super) fn height(ctx: &egui::Context) -> f32 {
    if ctx.content_rect().height() < 480.0 {
        110.0
    } else {
        172.0
    }
}

/// The excerpt over the whole width in the colours of `look`; it fades to
/// another one, and follows a changed one (`edited`) at once.
pub(super) fn show(ui: &mut Ui, look: &Definition, edited: bool) {
    let ctx = ui.ctx().clone();
    let size = vec2(ui.available_width(), height(&ctx));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let name = texts::card_label(&look.name);
    crate::widgets::announce(&response, egui::Role::Image, &name);
    let theme = fading(&ctx, look, edited);
    paint(ui, rect, &theme);
}

/// The theme the excerpt is drawn in, on its way to `look`.
fn fading(ctx: &egui::Context, look: &Definition, edited: bool) -> std::sync::Arc<Theme> {
    #[derive(Clone)]
    struct Shown {
        look: Definition,
        saturation: Saturation,
        blend: Blend,
        frame: u64,
    }
    let id = Id::unique("gelabber-theme-excerpt");
    let (saturation, frame) = (prefs::saturation(ctx), ctx.cumulative_frame_nr());
    let wanted = || Theme::shown(look.clone(), saturation);
    let shown = ctx
        .data(|d| d.get_temp::<Shown>(id))
        // Drawn in the last frame; else the page is new.
        .filter(|shown| shown.frame + 1 >= frame);
    let blend = match shown {
        Some(shown) if shown.look == *look && shown.saturation == saturation => shown.blend,
        Some(mut shown) if !edited => {
            shown.blend.turn(ctx, wanted(), motion::LOOK);
            shown.blend
        }
        _ => Blend::resting(wanted()),
    };
    let theme = blend.at(ctx);
    let shown = Shown {
        look: look.clone(),
        saturation,
        blend,
        frame,
    };
    ctx.data_mut(|d| d.insert_temp(id, shown));
    theme
}

/// One of the messages of the excerpt.
struct Message {
    initials: &'static str,
    name: &'static str,
    minute: u32,
    text: &'static str,
    tone: usize,
}

/// Paints the excerpt in `rect`: as many messages as it has room for over
/// the field to write in.
pub(super) fn paint(ui: &Ui, rect: Rect, theme: &Theme) {
    let radius = theme.radius.lg;
    let painter = ui
        .painter()
        .with_clip_rect(rect.intersect(ui.painter().clip_rect()));
    theme
        .page_fill()
        .paint(&painter, rect, corner(radius), Stroke::NONE);
    let mut chat = rect;
    if rect.width() >= WITH_LIST {
        let (list, rest) = rect.split_left_right_at_x(rect.left() + LIST);
        channels(ui, &painter, list, theme, radius);
        chat = rest;
    }
    messages(ui, &painter, chat.shrink2(vec2(PAD, space::S3)), theme);
    painter.rect_stroke(
        rect,
        corner(radius),
        crate::widgets::line(ui.ctx(), theme.c.border),
        StrokeKind::Inside,
    );
}

/// The channel list at the left edge, in the colours of the sidebars.
fn channels(ui: &Ui, painter: &egui::Painter, rect: Rect, theme: &Theme, radius: f32) {
    let side = theme.sidebars.as_deref().unwrap_or(theme);
    let c = &side.c;
    let rounded = corner(radius);
    let left = egui::CornerRadius {
        ne: 0,
        se: 0,
        ..rounded
    };
    side.sidebar_fill().paint(painter, rect, left, Stroke::NONE);
    crate::widgets::rule_v(painter, c.border, rect.right() - 1.0, rect.y_range());
    const ROW: f32 = 28.0;
    let rows = [
        (Icon::Hash, texts::preview_general(), true),
        (Icon::Hash, texts::preview_games(), false),
        (Icon::Speaker, texts::preview_living_room(), false),
    ];
    let mut y = rect.top() + space::S3;
    for (icon, name, on) in rows {
        if y + ROW > rect.bottom() - space::S1 {
            break;
        }
        let row = Rect::from_min_size(
            pos2(rect.left() + space::S2, y),
            vec2(rect.width() - 2.0 * space::S2, ROW),
        );
        if on {
            painter.rect_filled(row, corner(theme.radius.sm), c.selected);
        }
        let color = if on { c.text } else { c.muted };
        let at = pos2(row.left() + space::S2, row.center().y - 7.0);
        icons::paint(painter, icon, at, 14.0, color);
        let words = Block::single(ui, name, text::UI, color);
        let at = pos2(at.x + 20.0, row.center().y - words.height() / 2.0);
        words.paint(painter, at);
        y += ROW + 2.0;
    }
}

fn messages(ui: &Ui, painter: &egui::Painter, rect: Rect, theme: &Theme) {
    let c = &theme.c;
    let kept = prefs::get(ui.ctx());
    let scale = kept.message_scale.factor();
    let body = text::BODY.size(text::BODY.size * scale);
    let compact = kept.message_display == MessageDisplay::Compact;
    let all = [
        Message {
            initials: "M",
            name: "Mara",
            minute: 42,
            text: texts::preview_question(),
            tone: 2,
        },
        Message {
            initials: texts::preview_you_initials(),
            name: texts::preview_you(),
            minute: 43,
            text: texts::preview_answer(),
            tone: 5,
        },
    ];
    let each = if compact {
        body.line_px() + space::S1_5
    } else {
        text::UI.line_px() + body.line_px() + space::S3
    };
    // Past its words a message has room for the next one.
    let one = each - if compact { space::S1_5 } else { space::S3 };
    // The field at the foot, unless not even one message fits over it.
    let mut end = rect.bottom();
    if rect.height() >= one + space::S1 + COMPOSER {
        let field = Rect::from_min_max(pos2(rect.left(), rect.bottom() - COMPOSER), rect.max);
        composer(ui, painter, field, theme);
        end = field.top() - space::S1;
    }
    let mut at = rect.min;
    for message in all {
        if at.y + one > end + 1.0 {
            break;
        }
        if compact {
            compactly(ui, painter, at, rect.right(), &message, body, theme);
        } else {
            let center = at + vec2(AVATAR / 2.0, AVATAR / 2.0 + 2.0);
            painter.circle_filled(center, AVATAR / 2.0, theme.tile(message.tone));
            let mark = Block::single(ui, message.initials, text::glyph(12.0), c.text);
            mark.paint(painter, center - mark.size() / 2.0);
            let x = at.x + AVATAR + space::S3;
            let name = Block::single(ui, message.name, text::UI.weight(600.0), c.text);
            name.paint(painter, pos2(x, at.y));
            let time = Block::single(ui, &clock(message.minute), text::TIME, c.muted);
            let beside = pos2(x + name.width() + space::S1_5, at.y + 2.0);
            time.paint(painter, beside);
            let line = text::line(ui, message.text, body, c.text, rect.right() - x);
            line.paint(painter, pos2(x, at.y + name.height()));
        }
        at.y += each;
    }
}

/// A message of the compact view: the time, the name and the text in a row.
fn compactly(
    ui: &Ui,
    painter: &egui::Painter,
    at: Pos2,
    right: f32,
    message: &Message,
    body: TextStyle,
    theme: &Theme,
) {
    let c = &theme.c;
    let time = Block::single(ui, &clock(message.minute), text::TIME, c.muted);
    let mid = at.y + body.line_px() / 2.0;
    time.paint(painter, pos2(at.x, mid - time.height() / 2.0));
    let x = at.x + time.width() + space::S2;
    let name = Block::single(ui, message.name, body.weight(600.0), c.text);
    name.paint(painter, pos2(x, at.y));
    let x = x + name.width() + space::S2;
    text::line(ui, message.text, body, c.text, right - x).paint(painter, pos2(x, at.y));
}

fn clock(minute: u32) -> String {
    intl::format_time(&intl::DateTime {
        year: 2026,
        month: 1,
        day: 1,
        weekday: 3,
        hour: 18,
        minute,
    })
}

/// The field to write in, with the button that sends in the accent.
fn composer(ui: &Ui, painter: &egui::Painter, rect: Rect, theme: &Theme) {
    let c = &theme.c;
    let field = &theme.field;
    painter.rect(
        rect,
        corner(field.radius),
        field.bg,
        crate::widgets::line(ui.ctx(), field.border),
        StrokeKind::Inside,
    );
    const SEND: f32 = 26.0;
    let send = Rect::from_center_size(
        pos2(rect.right() - COMPOSER / 2.0, rect.center().y),
        vec2(SEND, SEND),
    );
    let fill = theme.accent_fill();
    fill.paint(painter, send, corner(theme.radius.sm), Stroke::NONE);
    icons::paint_centered(painter, Icon::Send, send, 14.0, c.accent_ink);
    let x = rect.left() + space::S3;
    let room = send.left() - space::S2 - x;
    let words = text::line(ui, texts::preview_composer(), text::UI, c.muted, room);
    words.paint(painter, pos2(x, rect.center().y - words.height() / 2.0));
}

/// The four colours a theme is told by, as areas: the sidebar, the page, a
/// field on it and the accent.
pub(super) fn swatch(ui: &Ui, rect: Rect, look: &Definition, saturation: Saturation, radius: f32) {
    use crate::gradient::Fill;
    let shown = look.clone().faded(saturation);
    let c = &shown.colors;
    let painter = ui.painter();
    let page = Fill::new(c.background, shown.gradients.background);
    page.paint(painter, rect, corner(radius), Stroke::NONE);
    let (list, rest) = rect.split_left_right_at_fraction(0.3);
    let left = egui::CornerRadius {
        ne: 0,
        se: 0,
        ..corner(radius)
    };
    Fill::new(c.panel, shown.gradients.sidebar).paint(painter, list, left, Stroke::NONE);
    let pad = (rect.height() * 0.16).round();
    let bar = (rect.height() * 0.28).round();
    let foot = Rect::from_min_max(
        pos2(rest.left() + pad, rest.bottom() - pad - bar),
        pos2(rest.right() - pad, rest.bottom() - pad),
    );
    let soft = corner(bar / 4.0);
    painter.rect_filled(foot, soft, c.surface);
    let send = foot.with_min_x(foot.right() - (bar * 1.4).min(foot.width() / 2.0));
    Fill::new(c.accent, shown.gradients.accent).paint(painter, send, soft, Stroke::NONE);
    let edge = crate::theme::mix(c.background, c.text, 0.16);
    painter.rect_stroke(
        rect,
        corner(radius),
        crate::widgets::line(ui.ctx(), edge),
        StrokeKind::Inside,
    );
}

/// The room under the picture of a [`face`].
pub(crate) const FACE_TEXT_H: f32 = 34.0;

/// A theme as a file in a chat shows it: the excerpt, `picture` high, and
/// its name. `rect` is the card without its border.
pub(crate) fn face(ui: &Ui, rect: Rect, look: &Definition, picture: f32) {
    let c = Theme::of(ui.ctx()).c;
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), picture));
    let theme = Theme::shown(look.clone(), prefs::saturation(ui.ctx()));
    paint(ui, top, &theme);
    let style: TextStyle = text::UI.weight(600.0);
    let name = text::line(ui, &look.name, style, c.text, rect.width() - 24.0);
    let y = top.bottom() + (FACE_TEXT_H - name.height()) / 2.0 + 2.0;
    name.paint(ui.painter(), pos2(rect.left() + 12.0, y));
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;
    use crate::screens::settings::prefs::Motion;

    /// GEL-911: the excerpt fades to the theme the pointer is on, follows an
    /// edited one at once, and does not fade under reduced motion.
    #[test]
    fn the_excerpt_fades_to_another_theme() {
        let _config = crate::platform::paths::testing::TempConfig::new("theme-excerpt");
        let page = |motion: Motion, edited: bool| -> Vec<Color32> {
            let ctx = egui::Context::default();
            prefs::update(&ctx, |p| p.motion = motion);
            let mut seen = Vec::new();
            for i in 0..14 {
                let look = [Definition::dark(), Definition::light()][usize::from(i > 1)].clone();
                let input = egui::RawInput {
                    time: Some(f64::from(i) / 60.0),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    seen.push(fading(ui.ctx(), &look, edited).c.bg);
                });
                out.textures_delta.clear();
            }
            seen.dedup();
            seen
        };
        let (dark, light) = (Theme::dark().c.bg, Theme::light().c.bg);
        let seen = page(Motion::Full, false);
        assert_eq!((seen[0], *seen.last().unwrap()), (dark, light));
        assert!(seen.len() > 4, "{seen:?}");
        assert_eq!(page(Motion::Full, true), [dark, light]);
        assert_eq!(page(Motion::Reduce, false), [dark, light]);
    }
}
