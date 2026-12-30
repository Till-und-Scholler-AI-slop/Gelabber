//! The one hint on a Live's picture about why it stutters (GEL-226), with
//! the step that helps (voice/PictureHint.tsx, viewer.css
//! `.voice-video-hint`). `gelabber_call::live_causes` decides which.

use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_call::Call;
use gelabber_call::live_causes::LiveHint;
use gelabber_i18n::{settings as settings_texts, voice as texts};

use super::call_bar::action_width;
use super::look;
use super::session::Picture;
use crate::icons::{self, Icon};
use crate::screens::settings::{media, prefs};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner};
use crate::widgets::{Button, IconButton, Popover};

/// The words' row, as high as the close button.
const ROW: f32 = 28.0;
const CLOSE: f32 = 28.0;
const ICON: f32 = 15.0;
const GAP: f32 = 8.0;
/// A picture less wide than this has room for the words alone, and below
/// the second for the sign alone.
const ACTIONS_FROM: f32 = 280.0;
const WORDS_FROM: f32 = 200.0;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Software,
    LowerQuality,
    Smooth,
    SmoothView,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Software => settings_texts::media_trouble_software(),
            Self::LowerQuality => texts::slow_lower_quality(),
            Self::Smooth => texts::slow_smooth(),
            Self::SmoothView => texts::slow_smooth_view(),
        }
    }
}

fn words(hint: LiveHint, owner: &str) -> String {
    match hint {
        LiveHint::Encoder => texts::slow_encoder().into(),
        LiveHint::Cpu => texts::slow_cpu().into(),
        LiveHint::Upload => texts::slow_upload().into(),
        LiveHint::Download => texts::slow_download().into(),
        LiveHint::OwnerCpu => texts::slow_owner_cpu(owner),
        LiveHint::OwnerUpload => texts::slow_owner_upload(owner),
    }
}

fn actions(ui: &Ui, pic: &Picture, hint: LiveHint) -> Vec<Action> {
    match hint {
        LiveHint::Encoder => vec![Action::Software],
        LiveHint::Cpu | LiveHint::Upload => {
            let sharp = prefs::get(ui.ctx()).screen_mode == "sharp";
            let mut list = vec![Action::LowerQuality];
            list.extend(sharp.then_some(Action::Smooth));
            list
        }
        LiveHint::Download if pic.view_mode != Some(false) => vec![Action::SmoothView],
        _ => vec![],
    }
}

/// Over the bottom left of `area`; nothing on a camera, on a Live nobody
/// watches here, and without a cause.
pub fn show(ui: &mut Ui, call: &Call, pic: &Picture, owner: &str, area: Rect) {
    let live = pic.id.kind == super::stage::Kind::Live && (pic.own || pic.watching);
    let Some(hint) = call
        .with_state(|s| s.live_causes.hint(pic.id.user))
        .filter(|_| live)
    else {
        return;
    };
    let id = Id::unique(("voice-picture-hint", pic.id.user, ui.layer_id()));
    let theme = Theme::of(ui.ctx());
    let words = words(hint, owner);
    let width = area.width();
    let style = if width < ACTIONS_FROM {
        text::META
    } else {
        text::UI
    };
    // `.voice-video-hint`: padding 4, 10 before the sign.
    let around = 10.0 + GAP + CLOSE + 4.0;
    let room = (width - around - ICON - GAP).max(1.0);
    let block =
        (width >= WORDS_FROM).then(|| Block::wrapped(ui, &words, style, Color32::WHITE, room));
    let words_size = block.as_ref().map_or(Vec2::ZERO, |b| b.size());
    let head = vec2(
        ICON + block.as_ref().map_or(0.0, |_| GAP + words_size.x),
        words_size.y.max(ROW),
    );
    // The buttons follow the words, in as many rows as they need.
    let inner = width - around;
    let mut at = vec2(head.x, 0.0);
    let mut size = head;
    let mut row = head.y;
    let mut buttons: Vec<(Action, Vec2, f32)> = Vec::new();
    let list = if width < ACTIONS_FROM {
        vec![]
    } else {
        actions(ui, pic, hint)
    };
    for action in list {
        let w = action_width(ui, action.label());
        if at.x + GAP + w > inner {
            at = vec2(-GAP, at.y + row + 4.0);
            row = 0.0;
        }
        at.x += GAP;
        buttons.push((action, at, w));
        at.x += w;
        row = row.max(control::SM);
        size = size.max(vec2(at.x, at.y + row));
    }
    let outer = vec2(around + size.x, size.y + 8.0);
    let rect = Rect::from_min_size(pos2(area.left(), area.bottom() - outer.y), outer);
    // Presses on it are not the picture's.
    ui.interact(rect, id, Sense::click());
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), look::pill(0.86));
    let origin = rect.min + vec2(10.0, 4.0);
    let beside = buttons.iter().any(|(_, at, _)| at.y == 0.0);
    let first_row = head.y.max(if beside { control::SM } else { 0.0 });
    let mid = origin.y + first_row / 2.0;
    icons::paint(
        ui.painter(),
        Icon::Warning,
        pos2(origin.x, mid - ICON / 2.0),
        ICON,
        theme.c.warning,
    );
    let mut heard = Rect::from_center_size(pos2(origin.x + ICON / 2.0, mid), Vec2::splat(ICON));
    if let Some(block) = &block {
        let at = pos2(origin.x + ICON + GAP, mid - block.height() / 2.0);
        block.paint(ui.painter(), at);
        heard = heard.union(Rect::from_min_size(at, block.size()));
    }
    let status = ui.interact(heard, id.with("words"), Sense::hover());
    crate::widgets::announce(&status, egui::Role::Status, &words);
    ui.ctx().accesskit_node_builder(status.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
    let close = IconButton::new(Icon::Close, texts::dock_dismiss_notice())
        .size(CLOSE)
        .icon_size(14.0)
        .at(Rect::from_min_size(
            pos2(rect.right() - 4.0 - CLOSE, mid - CLOSE / 2.0),
            Vec2::splat(CLOSE),
        ));
    if ui.add(close).clicked() {
        call.close_live_hint(pic.id.user, hint);
    }
    for (action, at, w) in buttons {
        let y = if at.y == 0.0 {
            mid - control::SM / 2.0
        } else {
            origin.y + at.y
        };
        let place = Rect::from_min_size(pos2(origin.x + at.x, y), vec2(w, control::SM));
        let pressed = ui.put(place, Button::new(action.label()).small()).clicked();
        match action {
            Action::LowerQuality => quality(ui, call, id.with("quality"), place, pressed),
            _ if !pressed => {}
            Action::Software => {
                prefs::update(ui.ctx(), |p| p.video.software = true);
                call.close_live_hint(pic.id.user, hint);
            }
            Action::Smooth => prefs::update(ui.ctx(), |p| p.screen_mode = "smooth".into()),
            Action::SmoothView => call.set_view_mode(pic.id.user, Some(false)),
        }
    }
}

/// The Live's quality (GEL-209), above the button that opens it.
fn quality(ui: &Ui, call: &Call, id: Id, button: Rect, pressed: bool) {
    let ctx = ui.ctx().clone();
    let was = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let mut open = was != pressed;
    if open {
        let mut p = prefs::get(&ctx);
        let before = p.clone();
        let shown = Popover::new(id, button)
            .padding(8.0)
            .above()
            .min_width(320.0)
            .show(&ctx, |ui| {
                ui.set_width(320.0 - 18.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                media::live_quality(ui, call, &mut p);
            });
        if p != before {
            prefs::update(&ctx, |q| *q = p);
        }
        open = shown.is_some();
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
}
