//! The crop step before an image uploads (GEL-328): the picture, the
//! banner or the server image is moved and zoomed under a mask of the
//! target's shape, and only "Anwenden" hands the chosen rectangle on.
//! The math is the web's `cropRect` (web/src/auth/avatarImage.ts) with the
//! same numbers; the dialog draws a downscaled preview, the caller renders
//! the full picture ([`crate::screens::settings::controls::render`]).

use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{Color32, Id, Key, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};

use super::{Button, Modal};
use crate::screens::settings::controls;
use crate::theme::{Theme, corner};

/// The mask's outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropShape {
    /// The avatar.
    Round,
    /// The server tile: its 22 of 64 px corner radius, scaled.
    Rounded,
    /// The banner.
    Rect,
}

/// What a crop becomes: the uploaded size and the shape it is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CropTarget {
    pub w: u32,
    pub h: u32,
    pub shape: CropShape,
}

impl CropTarget {
    pub const AVATAR: Self = Self {
        w: 256,
        h: 256,
        shape: CropShape::Round,
    };
    pub const BANNER: Self = Self {
        w: 960,
        h: 320,
        shape: CropShape::Rect,
    };
    pub const SERVER_IMAGE: Self = Self {
        w: 256,
        h: 256,
        shape: CropShape::Rounded,
    };

    /// The mask on a 400 px stage: the target's ratio fitted into 360×240.
    fn mask(self) -> Vec2 {
        let (w, h) = (self.w as f32, self.h as f32);
        let scale = (360.0 / w).min(240.0 / h);
        vec2(w, h) * scale
    }

    /// The mask's corner radius at `size`.
    fn radius(self, size: Vec2) -> f32 {
        match self.shape {
            CropShape::Round => size.min_elem() / 2.0,
            CropShape::Rounded => size.x * 22.0 / 64.0,
            CropShape::Rect => 0.0,
        }
    }
}

/// A rectangle of the source picture, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How the picture lies under the mask: `zoom` in 1..=4 (1 is today's
/// centred crop), `(cx, cy)` the crop's centre in source pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropView {
    pub zoom: f64,
    pub cx: f64,
    pub cy: f64,
}

pub const MIN_ZOOM: f64 = 1.0;
pub const MAX_ZOOM: f64 = 4.0;

impl CropView {
    /// The centred crop at zoom 1.
    pub fn centred((sw, sh): (f64, f64)) -> Self {
        Self {
            zoom: MIN_ZOOM,
            cx: sw / 2.0,
            cy: sh / 2.0,
        }
    }

    /// The view `crop_rect` actually shows: zoom clamped, the centre that
    /// of the clamped rectangle, so the picture always covers the mask.
    pub fn normalised(self, src: (f64, f64), target: CropTarget) -> Self {
        let zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let r = crop_rect(src, target, Self { zoom, ..self });
        Self {
            zoom,
            cx: r.x + r.width / 2.0,
            cy: r.y + r.height / 2.0,
        }
    }
}

/// The rectangle of a `src`-sized picture that `view` puts under the mask
/// (the web's `cropRect`).
pub fn crop_rect((sw, sh): (f64, f64), target: CropTarget, view: CropView) -> CropRect {
    let (tw, th) = (f64::from(target.w), f64::from(target.h));
    let bw = sw.min(sh * tw / th);
    let bh = bw * th / tw;
    let z = view.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let (width, height) = (bw / z, bh / z);
    CropRect {
        x: (view.cx - width / 2.0).clamp(0.0, sw - width),
        y: (view.cy - height / 2.0).clamp(0.0, sh - height),
        width,
        height,
    }
}

/// A decoded picture, upright (EXIF orientation applied): the whole of it
/// for the upload, and a texture at most [`PREVIEW_SIDE`] px for the
/// dialog.
pub struct Picture {
    pub full: Arc<image::DynamicImage>,
    pub preview: egui::TextureHandle,
}

/// The preview texture's longer side at most.
pub const PREVIEW_SIDE: u32 = 1024;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Apply(CropRect),
    Cancel,
}

/// The open crop dialog.
pub struct CropDialog {
    target: CropTarget,
    picture: Picture,
    view: CropView,
}

/// Zoom per "+" or "-".
const KEY_ZOOM: f64 = 1.25;
/// An arrow key moves the picture by this share of the mask.
const KEY_PAN: f64 = 0.05;

impl CropDialog {
    pub fn new(target: CropTarget, picture: Picture) -> Self {
        let view = CropView::centred(size(&picture.full));
        Self {
            target,
            picture,
            view,
        }
    }

    /// The whole picture, for rendering what [`Outcome::Apply`] chose.
    pub fn picture(&self) -> Arc<image::DynamicImage> {
        self.picture.full.clone()
    }

    fn src(&self) -> (f64, f64) {
        size(&self.picture.full)
    }

    fn rect(&self) -> CropRect {
        crop_rect(self.src(), self.target, self.view)
    }

    fn set(&mut self, view: CropView) {
        self.view = view.normalised(self.src(), self.target);
    }

    /// Draws the dialog; `Some` once it was applied or cancelled.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Outcome> {
        let id = Id::unique("gelabber-crop");
        let (mut apply, mut cancel) = (false, false);
        let output = Modal::new("crop", gelabber_i18n::common::crop_title()).show(
            ctx,
            |ui| self.body(ui, id),
            Some(&mut |ui: &mut egui::Ui| {
                crate::screens::shell::overlays::row(ui, 36.0, 8.0, |ui| {
                    cancel |= ui
                        .add(Button::new(gelabber_i18n::common::cancel()).ghost())
                        .clicked();
                    apply |= ui
                        .add(Button::new(gelabber_i18n::common::crop_apply()).primary())
                        .clicked();
                });
            }),
        );
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        if output.close_requested || cancel {
            Some(Outcome::Cancel)
        } else if apply || enter {
            Some(Outcome::Apply(self.rect()))
        } else {
            None
        }
    }

    /// The stage with the picture under its mask, and the zoom slider.
    fn body(&mut self, ui: &mut egui::Ui, id: Id) {
        let width = ui.available_width();
        let stage = Rect::from_min_size(ui.cursor().min, vec2(width, (width * 0.75).round()));
        let stage_id = id.with("stage");
        let response = ui.interact(stage, stage_id, Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::new(egui::Role::Image));
        ui.allocate_exact_size(stage.size(), Sense::hover());
        if crate::widgets::field::mounted(ui.ctx(), id.with("mounted"))
            || response.drag_started()
            || response.clicked()
        {
            response.request_focus();
        }
        let mask_size = self.target.mask();
        let fit = ((stage.width() - 32.0) / mask_size.x)
            .min((stage.height() - 32.0) / mask_size.y)
            .min(1.0);
        let mask = Rect::from_center_size(stage.center(), mask_size * fit);

        // Pointer: drag moves the picture with it, the wheel and a pinch zoom.
        let mut view = self.view;
        let rect = self.rect();
        let per_point = rect.width / f64::from(mask.width());
        if response.dragged() {
            let d = response.drag_delta();
            view.cx -= f64::from(d.x) * per_point;
            view.cy -= f64::from(d.y) * per_point;
        }
        if response.hovered() {
            let (scroll, pinch) = ui.input_mut(|i| {
                let scroll = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta = Vec2::ZERO;
                (scroll, i.zoom_delta())
            });
            // Wheel up zooms in: 1.1 per 100 points.
            view.zoom *= 1.1_f64.powf(f64::from(scroll) / 100.0) * f64::from(pinch);
        }
        // Keys: the arrows are the stage's while it has the focus.
        if response.has_focus() {
            let arrows = egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(stage_id, arrows));
            let (dx, dy) = ui.input(|i| {
                let n = |k| i.num_presses(k) as f64;
                (
                    n(Key::ArrowRight) - n(Key::ArrowLeft),
                    n(Key::ArrowDown) - n(Key::ArrowUp),
                )
            });
            view.cx -= dx * KEY_PAN * rect.width;
            view.cy -= dy * KEY_PAN * rect.height;
        }
        let steps = ui.input(|i| {
            if i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt {
                return 0;
            }
            let n = |k| i.num_presses(k) as i32;
            n(Key::Plus) + n(Key::Equals) - n(Key::Minus)
        });
        view.zoom *= KEY_ZOOM.powi(steps);
        self.set(view);
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        self.paint(ui, stage, mask);

        ui.add_space(16.0);
        let label = gelabber_i18n::common::crop_zoom();
        let theme = Theme::of(ui.ctx());
        let block = crate::text::Block::single(ui, label, crate::text::UI, theme.c.text);
        block.paint(ui.painter(), ui.cursor().min);
        ui.add_space(block.height() + 8.0);
        let mut zoom = self.view.zoom;
        if controls::slider_named(
            ui,
            "crop-zoom",
            label,
            &mut zoom,
            (MIN_ZOOM, MAX_ZOOM, 0.01),
            false,
        ) {
            self.set(CropView { zoom, ..self.view });
        }
    }

    /// The whole picture with the crop on the mask, veiled outside it.
    fn paint(&self, ui: &egui::Ui, stage: Rect, mask: Rect) {
        let theme = Theme::of(ui.ctx());
        let painter = ui.painter_at(stage);
        painter.rect_filled(stage, corner(theme.radius.md), STAGE);
        let rect = self.rect();
        let scale = f64::from(mask.width()) / rect.width;
        let (sw, sh) = self.src();
        let at = |x: f64, y: f64| {
            pos2(
                mask.left() + ((x - rect.x) * scale) as f32,
                mask.top() + ((y - rect.y) * scale) as f32,
            )
        };
        painter.image(
            self.picture.preview.id(),
            Rect::from_min_max(at(0.0, 0.0), at(sw, sh)),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let outline = contour(mask, self.target.radius(mask.size()));
        painter.add(veil(&outline, mask.center()));
        painter.add(Shape::closed_line(outline, Stroke::new(1.0, OUTLINE)));
    }
}

fn size(image: &image::DynamicImage) -> (f64, f64) {
    (f64::from(image.width()), f64::from(image.height()))
}

/// The stage under the picture.
const STAGE: Color32 = Color32::from_rgb(12, 13, 15);
/// Black at 60 % outside the mask.
const VEIL: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 153);
const OUTLINE: Color32 = Color32::from_rgba_premultiplied(204, 204, 204, 204);

/// The outline of `rect` with corners of `radius`, clockwise.
fn contour(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    if r <= 0.0 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    const SEGMENTS: usize = 16;
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0_f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut points = Vec::with_capacity(4 * (SEGMENTS + 1));
    for (centre, start) in corners {
        for i in 0..=SEGMENTS {
            let a = (start + 90.0 * i as f32 / SEGMENTS as f32).to_radians();
            points.push(centre + vec2(a.cos(), a.sin()) * r);
        }
    }
    points
}

/// Everything outside the convex `outline` (around `centre`) darkened: a
/// band from each outline point far out along its ray from the centre.
fn veil(outline: &[Pos2], centre: Pos2) -> Shape {
    let mut mesh = Mesh::default();
    for &p in outline {
        mesh.colored_vertex(p, VEIL);
        mesh.colored_vertex(centre + (p - centre) * 40.0, VEIL);
    }
    let n = outline.len() as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        let (near, far, next_near, next_far) = (2 * i, 2 * i + 1, 2 * j, 2 * j + 1);
        mesh.add_triangle(near, far, next_far);
        mesh.add_triangle(near, next_far, next_near);
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(zoom: f64, cx: f64, cy: f64) -> CropView {
        CropView { zoom, cx, cy }
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> CropRect {
        CropRect {
            x,
            y,
            width,
            height,
        }
    }

    /// The fixtures the web's `cropRect` is tested with too.
    #[test]
    fn crop_rect_matches_the_shared_fixtures() {
        let cases = [
            (
                (1200.0, 400.0),
                CropTarget::BANNER,
                None,
                rect(0.0, 0.0, 1200.0, 400.0),
            ),
            (
                (900.0, 1200.0),
                CropTarget::BANNER,
                None,
                rect(0.0, 450.0, 900.0, 300.0),
            ),
            (
                (400.0, 300.0),
                CropTarget::AVATAR,
                None,
                rect(50.0, 0.0, 300.0, 300.0),
            ),
            (
                (400.0, 300.0),
                CropTarget::AVATAR,
                Some(view(2.0, 0.0, 0.0)),
                rect(0.0, 0.0, 150.0, 150.0),
            ),
            (
                (400.0, 300.0),
                CropTarget::AVATAR,
                Some(view(2.0, 400.0, 300.0)),
                rect(250.0, 150.0, 150.0, 150.0),
            ),
            (
                (400.0, 300.0),
                CropTarget::AVATAR,
                Some(view(10.0, 200.0, 150.0)),
                rect(162.5, 112.5, 75.0, 75.0),
            ),
            (
                (400.0, 300.0),
                CropTarget::AVATAR,
                Some(view(0.5, 0.0, 0.0)),
                rect(0.0, 0.0, 300.0, 300.0),
            ),
        ];
        for (src, target, v, want) in cases {
            let v = v.unwrap_or_else(|| CropView::centred(src));
            assert_eq!(crop_rect(src, target, v), want, "{src:?} {target:?} {v:?}");
        }
    }

    /// A view pushed past the edge and the zoom range comes back as the
    /// one it shows, and stays there.
    #[test]
    fn a_normalised_view_never_drifts_outside() {
        let src = (400.0, 300.0);
        let target = CropTarget::AVATAR;
        let v = view(10.0, -500.0, 900.0).normalised(src, target);
        assert_eq!(v, view(4.0, 37.5, 262.5));
        assert_eq!(v.normalised(src, target), v);
        assert_eq!(crop_rect(src, target, v), rect(0.0, 225.0, 75.0, 75.0));
    }

    type Shown = (Option<CropDialog>, Option<Outcome>);

    /// The dialog alone over a `w`×`h` picture of one colour, until it
    /// answers.
    fn dialog(
        target: CropTarget,
        (w, h): (u32, u32),
        drawn: bool,
    ) -> egui_kittest::Harness<'static, Shown> {
        let mut builder = egui_kittest::Harness::builder()
            .with_size(vec2(640.0, 640.0))
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            });
        if drawn {
            builder = builder.renderer(crate::app::testkit::gpu_renderer());
        }
        builder.build_ui_state(
            move |ui, (dialog, outcome): &mut Shown| {
                let dialog = dialog.get_or_insert_with(|| {
                    let full =
                        image::RgbaImage::from_pixel(w, h, image::Rgba([230, 230, 230, 255]));
                    let pixels = egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        full.as_raw(),
                    );
                    let preview = ui.ctx().load_texture("test", pixels, Default::default());
                    let full = Arc::new(image::DynamicImage::ImageRgba8(full));
                    CropDialog::new(target, Picture { full, preview })
                });
                if outcome.is_none() {
                    *outcome = dialog.show(ui.ctx());
                }
            },
            (None, None),
        )
    }

    /// "+" zooms by 1.25 around the centre, an arrow moves the picture by
    /// 5 % of the mask, Enter applies: the web's numbers.
    #[test]
    fn keys_zoom_move_and_apply() {
        let mut h = dialog(CropTarget::AVATAR, (400, 300), false);
        h.run();
        h.key_press(Key::Plus);
        h.run();
        h.key_press(Key::ArrowRight);
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(
            h.state().1,
            Some(Outcome::Apply(rect(68.0, 30.0, 240.0, 240.0)))
        );
    }

    /// Esc cancels.
    #[test]
    fn escape_cancels() {
        let mut h = dialog(CropTarget::AVATAR, (400, 300), false);
        h.run();
        h.key_press(Key::Escape);
        h.run();
        assert_eq!(h.state().1, Some(Outcome::Cancel));
    }

    /// The light picture shows in the mask and darkened outside it: a
    /// circle for the picture, a rectangle for the banner.
    #[test]
    fn the_mask_has_the_targets_shape() {
        use egui_kittest::kittest::Queryable;
        let shot = |target: CropTarget| {
            let mut h = dialog(target, (1200, 900), true);
            h.run();
            let stage = h.get_by_role(egui::accesskit::Role::Image).rect();
            let image = h.render().expect("rendered");
            let ppp = h.ctx.pixels_per_point();
            let at = move |p: Pos2| {
                let px = image.get_pixel((p.x * ppp) as u32, (p.y * ppp) as u32);
                px[0]
            };
            (stage.center(), at)
        };
        let (c, avatar) = shot(CropTarget::AVATAR);
        assert!(avatar(c) > 200, "lit in the middle: {}", avatar(c));
        // Inside the 240 px square, outside its circle.
        let corner = c + vec2(112.0, 112.0);
        assert!(
            avatar(corner) < 120,
            "veiled at the corner: {}",
            avatar(corner)
        );
        let (c, banner) = shot(CropTarget::BANNER);
        let corner = c + vec2(172.0, 52.0);
        assert!(
            banner(corner) > 200,
            "lit at the corner: {}",
            banner(corner)
        );
        let below = c + vec2(0.0, 75.0);
        assert!(banner(below) < 120, "veiled below: {}", banner(below));
    }
}
