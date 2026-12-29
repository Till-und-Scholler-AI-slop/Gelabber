//! `.qr-code`: a QR code in black on white, as scanners expect, also in a
//! dark theme (two-factor setup, device sign-in).

use egui::{Color32, Rect, Sense, Ui, vec2};
use qrcodegen::QrCode;

use crate::theme::{Theme, corner};

/// `.qr-code`: 200px, centred.
const QR_SIDE: f32 = 200.0;
/// The white margin a scanner needs around the code, in modules.
const QUIET_ZONE: i32 = 4;

/// `qr` in black on white, as scanners expect, also in a dark theme.
pub fn qr_code(ui: &mut Ui, qr: &QrCode, label: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), QR_SIDE), Sense::hover());
    let side = Rect::from_center_size(row.center(), vec2(QR_SIDE, QR_SIDE));
    qr_code_at(ui, side, qr, label);
}

/// [`qr_code`] in the square `side`.
pub fn qr_code_at(ui: &Ui, side: Rect, qr: &QrCode, label: &str) {
    let side = crate::widgets::snap(ui.ctx(), side);
    let response = ui.interact(side, ui.scope_id().with("qr-code"), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Image, label);
    let theme = Theme::of(ui.ctx());
    ui.painter()
        .rect_filled(side, corner(theme.radius.sm), Color32::WHITE);
    // Whole device pixels per module, so the edges stay sharp.
    let ppp = ui.ctx().pixels_per_point();
    let modules = qr.size() + 2 * QUIET_ZONE;
    let module = ((side.width() * ppp / modules as f32).floor() / ppp).max(1.0 / ppp);
    let margin = ((side.width() - module * qr.size() as f32) / 2.0 * ppp).round() / ppp;
    let mut mesh = egui::Mesh::default();
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) {
                let at = side.min + vec2(margin + x as f32 * module, margin + y as f32 * module);
                mesh.add_colored_rect(
                    Rect::from_min_size(at, vec2(module, module)),
                    Color32::BLACK,
                );
            }
        }
    }
    ui.painter().add(mesh);
}
