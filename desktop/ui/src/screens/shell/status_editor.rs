//! The status editor (GEL-111), one part for the account menu's status
//! card and Settings › Profil: the emoji button left of the text, "Löschen
//! nach" under them. The emoji comes from the reactions' picker without a
//! server's own; picking the chosen one again removes it. A v0.28 server
//! knows neither emoji nor end: then only the text shows (remove in v0.30).

use std::sync::Arc;

use chrono::{DateTime, Local, TimeZone, Utc};
use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ModeDuration, ProfilePatch, User};
use gelabber_i18n::shell;
use parking_lot::Mutex;
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::chat::emoji::{self, PickerEvent, PickerState};
use crate::screens::chat::own_emoji::OwnEmoji;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::TextField;
use crate::widgets::field::layout_unit;

/// `STATUS_TEXT_MAX` (auth/rules.ts).
pub(crate) const TEXT_MAX: usize = 80;

/// When a status ends ("Löschen nach"): today at midnight here, after one
/// of the lengths a mute offers (GEL-199), or never.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ClearAfter {
    #[default]
    Today,
    After(ModeDuration),
    Never,
}

impl ClearAfter {
    /// The choices, in their order.
    pub(crate) const ALL: [Self; 8] = [
        Self::Today,
        Self::After(ModeDuration::QuarterHour),
        Self::After(ModeDuration::Hour),
        Self::After(ModeDuration::ThreeHours),
        Self::After(ModeDuration::EightHours),
        Self::After(ModeDuration::Day),
        Self::After(ModeDuration::ThreeDays),
        Self::Never,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Today => shell::status_clear_today(),
            Self::After(ModeDuration::Forever) | Self::Never => shell::status_clear_never(),
            Self::After(duration) => super::overlays::notify::duration_name(duration),
        }
    }

    /// The end, from `now` on this device; none for no end.
    pub(crate) fn until(self, now: DateTime<Local>) -> Option<DateTime<Utc>> {
        match self {
            Self::Today => {
                let next_day = now.date_naive().succ_opt()?.and_hms_opt(0, 0, 0)?;
                let midnight = Local
                    .from_local_datetime(&next_day)
                    .earliest()
                    .unwrap_or(now + chrono::Duration::days(1));
                Some(midnight.with_timezone(&Utc))
            }
            Self::After(duration) => duration.until(now.with_timezone(&Utc)),
            Self::Never => None,
        }
    }

    fn key(self) -> String {
        Self::ALL
            .iter()
            .position(|c| *c == self)
            .unwrap_or_default()
            .to_string()
    }
}

/// The status as typed: text, emoji ("" for none) and the end picked;
/// `None` while "Heute", the default, was not picked.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StatusDraft {
    pub text: String,
    pub emoji: String,
    pub clear: Option<ClearAfter>,
}

impl StatusDraft {
    pub(crate) fn of(user: &User) -> Self {
        Self {
            text: user.status_text.clone().unwrap_or_default(),
            emoji: user.status_emoji.clone().unwrap_or_default(),
            clear: None,
        }
    }

    fn text_now(&self) -> String {
        self.text.replace("\r\n", "\n").trim().to_owned()
    }

    /// Something differs from `saved`'s status: the text, or on a server
    /// that takes them the emoji or a picked end.
    pub(crate) fn changed(&self, saved: &User) -> bool {
        let text = self.text_now() != saved.status_text.clone().unwrap_or_default();
        let extras = saved.status_extras()
            && (self.emoji != saved.status_emoji.clone().unwrap_or_default()
                || self.clear.is_some());
        text || extras
    }

    /// Puts the status into `patch` when it [`changed`](Self::changed):
    /// on a server that takes them as one unit with its emoji and end,
    /// counted from `now` (none without text and emoji).
    pub(crate) fn apply(&self, saved: &User, now: DateTime<Local>, patch: &mut ProfilePatch) {
        if !self.changed(saved) {
            return;
        }
        let text = self.text_now();
        if saved.status_extras() {
            let until = if text.is_empty() && self.emoji.is_empty() {
                None
            } else {
                self.clear.unwrap_or_default().until(now)
            };
            patch.status_emoji = Some(self.emoji.clone());
            patch.status_until = Some(until);
        }
        patch.status_text = Some(text);
    }
}

/// What the editor did this frame.
pub(crate) struct Edited {
    /// The draft changed.
    pub changed: bool,
    /// Enter in the text field.
    pub submitted: bool,
    /// The row of the emoji button and the text field.
    pub row: Rect,
}

/// The editor for one draft; `field` names its text field.
pub(crate) struct StatusEditor<'a> {
    field: &'static str,
    label: &'a str,
    hint: Option<&'a str>,
    error: Option<&'a str>,
    extras: bool,
    reserve: f32,
}

impl<'a> StatusEditor<'a> {
    /// `extras`: the server takes an emoji and an end
    /// ([`User::status_extras`]).
    pub(crate) fn new(field: &'static str, label: &'a str, extras: bool) -> Self {
        Self {
            field,
            label,
            hint: None,
            error: None,
            extras,
            reserve: 0.0,
        }
    }

    pub(crate) fn hint(mut self, hint: Option<&'a str>) -> Self {
        self.hint = hint;
        self
    }

    pub(crate) fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    /// Leaves `width` free right of the text field (a button there).
    pub(crate) fn reserve_right(mut self, width: f32) -> Self {
        self.reserve = width;
        self
    }

    /// Its height without hint or error.
    pub(crate) fn height(extras: bool) -> f32 {
        let label = layout_unit(text::UI.line_px()) + 6.0;
        label + 37.0 + if extras { 12.0 + label + 37.0 } else { 0.0 }
    }

    /// Draws it from the cursor down, as wide as `ui`; `me` and `images`
    /// for the picker.
    pub(crate) fn show(
        self,
        ui: &mut Ui,
        me: Uuid,
        images: &Images,
        draft: &mut StatusDraft,
    ) -> Edited {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let width = ui.available_width();
        let label_h = layout_unit(text::UI.line_px()) + 6.0;
        let top = ui.cursor().min;
        Block::single(ui, self.label, text::UI, c.text).paint(ui.painter(), top);
        ui.add_space(label_h);

        let row_top = ui.cursor().min;
        let field_left = if self.extras {
            row_top.x + 37.0 + 8.0
        } else {
            row_top.x
        };
        let field_rect = Rect::from_min_max(
            pos2(field_left, row_top.y),
            pos2(row_top.x + width - self.reserve, ui.max_rect().bottom()),
        );
        let mut field_ui = ui.new_child(UiBuilder::new().max_rect(field_rect));
        let field = TextField::new(self.field, &mut draft.text)
            .name(self.label)
            .char_limit(TEXT_MAX)
            .hint(self.hint)
            .error(self.error)
            .show(&mut field_ui);
        let mut changed = field.response.changed();
        let row = Rect::from_min_size(row_top, vec2(width, 37.0));
        if self.extras {
            let button = Rect::from_min_size(row_top, vec2(37.0, 37.0));
            if emoji_button(ui, self.field, button, &draft.emoji) {
                picking(ui.ctx(), self.field, true);
            }
        }
        let field_h = field_ui.min_rect().height().max(37.0);
        ui.advance_cursor_after_rect(Rect::from_min_size(row_top, vec2(width, field_h)));

        if self.extras {
            ui.add_space(12.0);
            let at = ui.cursor().min;
            Block::single(ui, shell::status_clear_after(), text::UI, c.text)
                .paint(ui.painter(), at);
            ui.add_space(label_h);
            let options: Vec<(String, String)> = ClearAfter::ALL
                .iter()
                .map(|c| (c.key(), c.label().to_owned()))
                .collect();
            let mut value = draft.clear.unwrap_or_default().key();
            let id = select_id(self.field);
            if controls::select_named(
                ui,
                id.as_str(),
                Some(shell::status_clear_after()),
                &options,
                &mut value,
            ) {
                draft.clear = ClearAfter::ALL.into_iter().find(|c| c.key() == value);
                changed = true;
            }
            changed |= pick(ui.ctx(), self.field, me, images, &mut draft.emoji);
        }
        Edited {
            changed,
            submitted: field.submitted,
            row,
        }
    }
}

/// The button with the chosen emoji, or a smiley without one; true when
/// pressed.
fn emoji_button(ui: &mut Ui, field: &str, rect: Rect, emoji: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, Id::unique(("status-emoji", field)), Sense::click());
    let name = if emoji.is_empty() {
        shell::status_emoji_choose()
    } else {
        shell::status_emoji_change()
    };
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::Button, true, name);
        info.current_text_value = Some(emoji.to_owned()).filter(|e| !e.is_empty());
        info
    });
    let focused = response.has_focus() && crate::widgets::keyboard_focus(ui.ctx());
    let shown = crate::widgets::snap(ui.ctx(), rect);
    crate::widgets::field_box(ui.painter(), shown, &theme, focused, false);
    if emoji.is_empty() {
        icons::paint(
            ui.painter(),
            Icon::Smile,
            rect.center() - vec2(9.0, 9.0),
            18.0,
            theme.c.muted,
        );
    } else {
        let glyph = Block::single(ui, emoji, text::BODY.size(18.0), theme.c.text);
        glyph.paint(ui.painter(), rect.center() - glyph.size() / 2.0);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(name).clicked()
}

fn select_id(field: &str) -> String {
    format!("{field}-clear-after")
}

fn picking_id(field: &str) -> Id {
    Id::unique(("status-emoji-picking", field))
}

fn picker_id(field: &str) -> Id {
    Id::unique(("status-emoji-picker", field))
}

/// Opens or closes the picker; closed, its search starts afresh.
fn picking(ctx: &egui::Context, field: &str, open: bool) {
    ctx.data_mut(|d| {
        d.insert_temp(picking_id(field), open);
        if !open {
            d.remove::<Arc<Mutex<PickerState>>>(picker_id(field));
        }
    });
}

fn is_picking(ctx: &egui::Context, field: &str) -> bool {
    ctx.data(|d| d.get_temp::<bool>(picking_id(field)))
        .unwrap_or(false)
}

/// The picker while it is open; true when the emoji changed.
fn pick(ctx: &egui::Context, field: &str, me: Uuid, images: &Images, emoji: &mut String) -> bool {
    if !is_picking(ctx, field) {
        return false;
    }
    let state: Arc<Mutex<PickerState>> = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<PickerState>>>(picker_id(field))
            .clone()
    });
    let marked: Vec<String> = Some(emoji.clone())
        .filter(|e| !e.is_empty())
        .into_iter()
        .collect();
    let own = OwnEmoji { list: &[], images };
    let event = emoji::show(
        ctx,
        ("status", field),
        shell::status_emoji_pick(),
        me,
        own,
        &marked,
        &mut state.lock(),
    );
    let Some(event) = event else {
        return false;
    };
    picking(ctx, field, false);
    match event {
        PickerEvent::Picked { emoji: picked, .. } => {
            if *emoji == picked {
                emoji.clear();
            } else {
                *emoji = picked;
            }
            true
        }
        PickerEvent::Closed => false,
    }
}

/// The editor of `field` has its picker or its list of ends open: a press
/// anywhere belongs to them, not to what the editor sits in.
pub(crate) fn busy(ctx: &egui::Context, field: &str) -> bool {
    is_picking(ctx, field) || controls::select_open(ctx, &select_id(field))
}

/// Esc closes the editor's open picker or list of ends, and only that:
/// true when it was the editor's. Asked before what the editor sits in
/// sees the key.
pub(crate) fn takes_escape(ctx: &egui::Context, field: &str) -> bool {
    if is_picking(ctx, field)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        picking(ctx, field, false);
        return true;
    }
    controls::select_takes_escape(ctx, &select_id(field))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GEL-111: "Heute" ends at the next midnight on this device; the
    /// lengths count from now; "Nicht löschen" has no end.
    #[test]
    fn clear_after_ends_as_it_says() {
        let now = Local::now();
        let today = ClearAfter::Today.until(now).expect("an end");
        let local = today.with_timezone(&Local);
        assert_eq!(local.date_naive(), now.date_naive().succ_opt().unwrap());
        assert_eq!(local.time(), chrono::NaiveTime::MIN);
        assert_eq!(
            ClearAfter::After(ModeDuration::Hour).until(now),
            Some(now.with_timezone(&Utc) + chrono::Duration::hours(1))
        );
        assert_eq!(ClearAfter::Never.until(now), None);
        assert_eq!(ClearAfter::default(), ClearAfter::Today);
    }
}
