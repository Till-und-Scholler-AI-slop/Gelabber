//! How good the camera's picture and a Live are, and what all videos
//! together may take: "Videoqualität", folded away under Ton & Video.

use egui::{Id, Rect, Role, Ui, UiBuilder, pos2, vec2};
use gelabber_call::Call;
use gelabber_i18n::settings as texts;

use super::status;
use crate::screens::settings::controls::{self, HINT, Named};
use crate::screens::settings::prefs::Prefs;
use crate::text::Block;
use crate::theme::{Theme, space};
use crate::widgets::unfold;

/// The field for a limit of one's own.
#[derive(Clone, Default)]
pub(super) struct LimitField {
    /// The limit as typed.
    text: Option<String>,
    /// The field was left (or Enter pressed) since it was shown or last
    /// typed in: a value it does not accept now says so (GEL-109).
    checked: bool,
}

/// The custom upload limit's range in Mbit/s (`VIDEO_UPLOAD_LIMIT_MBIT`):
/// below 0.5 Mbit/s no usable picture arrives, and 100 Mbit/s covers a 4K60
/// Live in H.264 with its simulcast layers. Limits stored before this range
/// keep applying.
pub const VIDEO_UPLOAD_LIMIT_MBIT: (f64, f64) = (0.5, 100.0);

/// The custom limit field's text in Mbit/s as bit/s (`uploadLimitFromField`),
/// `None` while it holds no accepted limit: empty, "0" on the way to "0.5",
/// or outside [`VIDEO_UPLOAD_LIMIT_MBIT`].
pub fn upload_limit_from_field(text: &str) -> Option<f64> {
    let mbit = text.trim().replace(',', ".").parse::<f64>().ok()?;
    let (min, max) = VIDEO_UPLOAD_LIMIT_MBIT;
    (mbit.is_finite() && (min..=max).contains(&mbit)).then(|| (mbit * 1_000_000.0).round())
}

/// The stored limit in bit/s as the field shows it, in Mbit/s.
fn stored_limit_text(stored: f64) -> String {
    format!("{}", stored / 1_000_000.0)
}

/// The field's text is no limit the field takes. The stored limit is no
/// error, also one stored before [`VIDEO_UPLOAD_LIMIT_MBIT`]: it keeps
/// applying.
fn limit_rejected(text: &str, stored: f64) -> bool {
    text != stored_limit_text(stored) && upload_limit_from_field(text).is_none()
}

/// What all videos together may take in the economy mode, in bit/s.
const ECONOMY: f64 = 2_500_000.0;

const RESOLUTIONS: [u32; 5] = [480, 720, 1080, 1440, 2160];
const FRAME_RATES: [u32; 5] = [15, 24, 30, 45, 60];

/// The height and frame rate of a profile id (`balanced` = 720p30).
fn profile(id: &str) -> (bool, u32, u32) {
    if let Some((h, f)) = id.split_once('p')
        && let (Ok(h), Ok(f)) = (h.parse(), f.parse())
    {
        return (false, h, f);
    }
    match id {
        "detail" => (false, 1080, 30),
        "smooth" => (false, 720, 60),
        _ => (true, 720, 30),
    }
}

/// The two lists a quality is chosen from, resolution and frame rate: what
/// each is called, its values and the one that counts.
struct Lists([List; 2]);

type List = (&'static str, Vec<(String, String)>, String);

const AUTO: &str = "auto";

fn lists(value: &str) -> Lists {
    let (auto, h, f) = profile(value);
    let automatic = |words: &str| (AUTO.to_owned(), words.to_owned());
    let mut heights = vec![automatic(texts::media_quality_resolution_auto())];
    heights.extend(RESOLUTIONS.map(|r| {
        let name = if r == 2160 {
            "4K (2160p)".to_owned()
        } else {
            format!("{r}p")
        };
        (r.to_string(), name)
    }));
    let mut rates = Vec::new();
    if auto {
        rates.push(automatic(texts::media_quality_frame_rate_auto()));
    }
    rates.extend(FRAME_RATES.map(|r| (r.to_string(), format!("{r} FPS"))));
    let now = |v: u32| if auto { AUTO.to_owned() } else { v.to_string() };
    Lists([
        (texts::media_quality_resolution(), heights, now(h)),
        (texts::media_quality_frame_rate(), rates, now(f)),
    ])
}

/// The quality `value` with the list `which` (0 the resolution, 1 the frame
/// rate) set to `to`. A frame rate chosen on automatic keeps the height
/// shown: 720p for a camera, 1080p for a screen.
fn changed(value: &str, screen: bool, which: usize, to: &str) -> String {
    let (auto, h, f) = profile(value);
    match (which, to.parse::<u32>()) {
        (0, Ok(h)) => format!("{h}p{f}"),
        (1, Ok(f)) if auto && screen => format!("1080p{f}"),
        (1, Ok(f)) => format!("{h}p{f}"),
        (1, Err(_)) => value.to_owned(),
        _ => "balanced".to_owned(),
    }
}

const FIELD: f32 = 37.0;

/// "Qualität" in the Live menu: resolution and frame rate, each under its
/// name, and under them when a running Live takes the choice later.
pub(crate) fn live_quality(ui: &mut Ui, call: &Call, p: &mut Prefs) {
    const WIDE: f32 = 172.0;
    let value = &mut p.screen_profile;
    let muted = Theme::of(ui.ctx()).c.muted;
    for (i, (label, options, mut now)) in lists(value).0.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(space::S2);
        }
        let width = ui.available_width();
        let (row, _) = ui.allocate_exact_size(
            vec2(width, crate::theme::control::FLOAT_FIELD),
            egui::Sense::hover(),
        );
        let block = Block::single(ui, label, HINT, muted);
        let at = pos2(row.left(), row.center().y - block.height() / 2.0);
        block.paint(ui.painter(), at);
        let field = UiBuilder::new().max_rect(row.with_min_x(row.right() - WIDE));
        let id = format!("live-menu-profile-{i}");
        let chosen = controls::place(ui, field, |ui| {
            controls::select_named(ui, id, Some(label), &options, &mut now)
        });
        if chosen {
            *value = changed(value, true, i, &now);
        }
    }
    if waits(call) {
        ui.add_space(space::S2);
        let width = ui.available_width();
        let words = texts::media_live_quality_waits();
        let id = "gelabber-live-menu-waits";
        controls::read_paragraph(ui, id, Role::Status, words, HINT, muted, width);
    }
}

/// The running Live could not take the chosen quality.
fn waits(call: &Call) -> bool {
    call.with_state(|s| s.live && s.live_quality_waits)
}

/// A setting with the resolution and the frame rate side by side.
fn quality_row(ui: &mut Ui, id: &str, name: Named<'_>, value: &mut String, screen: bool) {
    const EACH: f32 = 172.0;
    let label = name.label;
    let size = vec2(2.0 * EACH + space::S2, FIELD);
    controls::setting_row(ui, name, size, |ui| {
        let at = ui.max_rect();
        let each = (at.width() - space::S2) / 2.0;
        for (i, (what, options, mut now)) in lists(value).0.into_iter().enumerate() {
            let left = at.left() + i as f32 * (each + space::S2);
            let field = Rect::from_min_size(pos2(left, at.top()), vec2(each, FIELD));
            let builder = UiBuilder::new().max_rect(field);
            let (id, name) = (format!("{id}-{i}"), format!("{label}: {what}"));
            let chosen = controls::place(ui, builder, |ui| {
                controls::select_named(ui, id, Some(&name), &options, &mut now)
            });
            if chosen {
                *value = changed(value, screen, i, &now);
            }
        }
    });
}

/// Whether anything here is other than it comes.
pub(super) fn told(p: &Prefs) -> &'static str {
    let auto = profile(&p.camera_profile).0 && profile(&p.screen_profile).0;
    if auto && !p.economy_mode && p.video_upload_limit == 0.0 {
        texts::media_quality_automatic()
    } else {
        texts::media_quality_adjusted()
    }
}

/// What is folded away in "Videoqualität".
pub(super) fn rows(ui: &mut Ui, call: &Call, p: &mut Prefs, field: &mut LimitField) {
    let name = Named::new(texts::media_camera_quality());
    quality_row(ui, "camera-profile", name, &mut p.camera_profile, false);
    let name = Named::new(texts::media_live_quality());
    quality_row(ui, "screen-profile", name, &mut p.screen_profile, true);
    if waits(call) {
        let words = texts::media_live_quality_waits();
        status(ui, "gelabber-live-quality-waits", words);
    }
    let name = Named::new(texts::media_upload_economy()).hint(texts::media_upload_economy_off());
    controls::switch_row(ui, "economy-mode", name, &mut p.economy_mode, false);
    let without = if p.economy_mode {
        texts::media_upload_economy_limit(&mbit(ECONOMY))
    } else {
        texts::media_upload_no_limit().to_owned()
    };
    let choices = [without.as_str(), texts::media_upload_custom_limit()];
    let own = p.video_upload_limit > 0.0;
    let name = texts::media_upload_video_limit();
    let chosen = controls::choice_row(ui, "video-limit", name, &choices, usize::from(own));
    if let Some(i) = chosen {
        p.video_upload_limit = if i == 0 { 0.0 } else { 10_000_000.0 };
        *field = LimitField::default();
    }
    let own = p.video_upload_limit > 0.0;
    unfold(ui, Id::unique("gelabber-video-limit"), own, |ui| {
        limit_row(ui, p, field);
    });
}

/// The limit of one's own: a value the field does not accept keeps the
/// stored one, and once the field is left it says so with the range.
fn limit_row(ui: &mut Ui, p: &mut Prefs, field: &mut LimitField) {
    let stored = p.video_upload_limit;
    let mut typed = field
        .text
        .clone()
        .unwrap_or_else(|| stored_limit_text(stored));
    let refused = |field: &LimitField, typed: &str| field.checked && limit_rejected(typed, stored);
    let error = refused(field, &typed).then(|| {
        let (min, max) = VIDEO_UPLOAD_LIMIT_MBIT;
        texts::media_upload_custom_limit_error(min, max, &mbit(stored))
    });
    let name = texts::media_upload_custom_limit_unit();
    let out = controls::setting_row(ui, name, vec2(128.0, FIELD), |ui| {
        crate::widgets::TextField::new("video-upload-limit", &mut typed)
            .name(texts::media_upload_custom_limit_label())
            .invalid(error.is_some())
            .show(ui)
    });
    if out.response.changed() {
        if let Some(limit) = upload_limit_from_field(&typed) {
            p.video_upload_limit = limit;
        }
        field.text = Some(typed.clone());
        // Typing again: no error until the field is left again.
        field.checked = false;
    }
    // Leaving the field, also by Enter.
    if out.response.lost_focus() {
        field.checked = true;
    }
    // This frame's typing or leaving may change what the field says: draw
    // that at once.
    if refused(field, &typed) != error.is_some() {
        ui.ctx().request_repaint();
    }
    let Some(error) = error else { return };
    ui.ctx()
        .accesskit_node_builder(out.response.id, |node| node.set_description(error.as_str()));
    let color = Theme::of(ui.ctx()).c.danger;
    let width = ui.available_width();
    let id = "gelabber-upload-limit-error";
    controls::read_paragraph(ui, id, Role::Alert, &error, HINT, color, width);
    ui.add_space(space::S2);
}

fn mbit(bits: f64) -> String {
    texts::mbit(bits / 1_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_is_written_in_mbit() {
        assert_eq!(mbit(2_500_000.0), "2,5 Mbit/s");
        assert_eq!(mbit(10_000_000.0), "10 Mbit/s");
    }

    /// A height on automatic takes 30 frames, a frame rate the height that
    /// was shown; automatic takes both back.
    #[test]
    fn a_quality_changes_one_list_at_a_time() {
        assert_eq!(changed("balanced", false, 0, "1080"), "1080p30");
        assert_eq!(changed("balanced", false, 1, "60"), "720p60");
        assert_eq!(changed("balanced", true, 1, "60"), "1080p60");
        assert_eq!(changed("1440p60", true, 0, "480"), "480p60");
        assert_eq!(changed("1440p60", true, 1, "15"), "1440p15");
        assert_eq!(changed("1440p60", true, 0, AUTO), "balanced");
        assert_eq!(changed("smooth", false, 1, AUTO), "smooth");
    }
}
