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
/// of the lengths a mute offers (GEL-199), never, or at the end the saved
/// status has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ClearAfter {
    #[default]
    Today,
    After(ModeDuration),
    Never,
    Kept(DateTime<Utc>),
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

    pub(crate) fn label(self) -> String {
        match self {
            Self::Today => shell::status_clear_today().to_owned(),
            Self::After(ModeDuration::Forever) | Self::Never => {
                shell::status_clear_never().to_owned()
            }
            Self::After(duration) => super::overlays::notify::duration_name(duration).to_owned(),
            Self::Kept(until) => shell::status_clear_kept(&super::user_panel::mode_end(until)),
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
            Self::Kept(until) => Some(until),
        }
    }

    fn key(self) -> String {
        if matches!(self, Self::Kept(_)) {
            return "kept".to_owned();
        }
        Self::ALL
            .iter()
            .position(|c| *c == self)
            .unwrap_or_default()
            .to_string()
    }

    /// The saved status's end as a choice: "Heute" when it is the coming
    /// midnight, "Nicht löschen" without one, else that end kept. `None`
    /// for no status, or a server that knows no end.
    fn of_saved(user: &User, now: DateTime<Local>) -> Option<Self> {
        let has_status = user.status_text.as_deref().is_some_and(|t| !t.is_empty())
            || user.status_emoji.as_deref().is_some_and(|e| !e.is_empty());
        if !has_status {
            return None;
        }
        match user.status_until? {
            None => Some(Self::Never),
            Some(until) if Self::Today.until(now) == Some(until) => Some(Self::Today),
            Some(until) => Some(Self::Kept(until)),
        }
    }
}

/// The status as typed: text, emoji ("" for none) and the end; `None`
/// while a new status takes "Heute", the default, without it being picked.
/// A saved status starts with its own end ([`ClearAfter::of_saved`]), so
/// editing its text or emoji keeps it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StatusDraft {
    pub text: String,
    pub emoji: String,
    pub clear: Option<ClearAfter>,
    /// The saved status's end, offered as "Bis …" while it is not today's
    /// midnight.
    kept: Option<DateTime<Utc>>,
}

impl StatusDraft {
    pub(crate) fn of(user: &User) -> Self {
        Self::of_at(user, Local::now())
    }

    /// The saved status at `now`; one that has ended is none, the server
    /// takes it away within seconds.
    pub(crate) fn of_at(user: &User, now: DateTime<Local>) -> Self {
        if user
            .status_until
            .flatten()
            .is_some_and(|until| until <= now.with_timezone(&Utc))
        {
            return Self::default();
        }
        let clear = ClearAfter::of_saved(user, now);
        let kept = match clear {
            Some(ClearAfter::Kept(until)) => Some(until),
            _ => None,
        };
        Self {
            text: user.status_text.clone().unwrap_or_default(),
            emoji: user.status_emoji.clone().unwrap_or_default(),
            clear,
            kept,
        }
    }

    /// Follows the saved status from `loaded`, as last shown, to `saved`,
    /// as it is at `now`, unless it was edited. An edit stays, but an end it
    /// kept that has passed is "Heute" again.
    pub(crate) fn follow(&mut self, loaded: &Self, saved: &Self, now: DateTime<Local>) {
        if self == loaded {
            self.clone_from(saved);
            return;
        }
        let passed = |until: DateTime<Utc>| until <= now.with_timezone(&Utc);
        if self.kept.is_some_and(passed) {
            self.kept = None;
        }
        if matches!(self.clear, Some(ClearAfter::Kept(until)) if passed(until)) {
            self.clear = None;
        }
    }

    /// The choices of "Löschen nach": the kept end first, if any.
    fn choices(&self) -> Vec<ClearAfter> {
        self.kept
            .map(ClearAfter::Kept)
            .into_iter()
            .chain(ClearAfter::ALL)
            .collect()
    }

    fn text_now(&self) -> String {
        self.text.replace("\r\n", "\n").trim().to_owned()
    }

    /// Something differs from `saved`'s status at `now`: the text, or on a
    /// server that takes them the emoji or the end.
    pub(crate) fn changed(&self, saved: &User, now: DateTime<Local>) -> bool {
        let before = Self::of_at(saved, now);
        let text = self.text_now() != before.text;
        let extras =
            saved.status_extras() && (self.emoji != before.emoji || self.clear != before.clear);
        text || extras
    }

    /// Puts the status into `patch` when it [`changed`](Self::changed):
    /// on a server that takes them as one unit with its emoji and end,
    /// counted from `now` (none without text and emoji).
    pub(crate) fn apply(&self, saved: &User, now: DateTime<Local>, patch: &mut ProfilePatch) {
        if !self.changed(saved, now) {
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
            let title = shell::status_emoji_pick();
            changed |= emoji_field(ui, self.field, title, button, me, images, &mut draft.emoji);
        }
        let field_h = field_ui.min_rect().height().max(37.0);
        ui.advance_cursor_after_rect(Rect::from_min_size(row_top, vec2(width, field_h)));

        if self.extras {
            ui.add_space(12.0);
            let at = ui.cursor().min;
            Block::single(ui, shell::status_clear_after(), text::UI, c.text)
                .paint(ui.painter(), at);
            ui.add_space(label_h);
            let choices = draft.choices();
            let options: Vec<(String, String)> =
                choices.iter().map(|c| (c.key(), c.label())).collect();
            let mut value = draft.clear.unwrap_or_default().key();
            let id = select_id(self.field);
            if controls::select_named(
                ui,
                id.as_str(),
                Some(shell::status_clear_after()),
                &options,
                &mut value,
            ) {
                draft.clear = choices.into_iter().find(|c| c.key() == value);
                changed = true;
            }
        }
        Edited {
            changed,
            submitted: field.submitted,
            row,
        }
    }
}

/// The button in `rect` before a text field that picks one emoji of the
/// standard set, or none (""), and its picker, titled `title`: for a
/// status and a server tag (GEL-98), which are both seen outside any
/// server. True when the emoji changed.
pub(crate) fn emoji_field(
    ui: &mut Ui,
    field: &str,
    title: &str,
    rect: Rect,
    me: Uuid,
    images: &Images,
    emoji: &mut String,
) -> bool {
    if emoji_button(ui, field, rect, emoji) {
        picking(ui.ctx(), field, true);
    }
    pick(ui.ctx(), field, title, me, images, emoji)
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
fn pick(
    ctx: &egui::Context,
    field: &str,
    title: &str,
    me: Uuid,
    images: &Images,
    emoji: &mut String,
) -> bool {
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
        title,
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

    fn saved(until: Option<DateTime<Utc>>) -> User {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::nil(), "email": "lena@example.org", "name": "Lena", "username": "lena",
            "username_chosen": true, "created_at": "2026-01-01T00:00:00Z", "locale": "de",
            "status_text": "Im Urlaub", "status_emoji": "🌴", "status_until": until,
        }))
        .unwrap()
    }

    /// GEL-111: editing a saved status's text keeps its end, whether it ends
    /// in three days or never; it does not become "Heute".
    #[test]
    fn a_text_edit_keeps_the_saved_end() {
        let now = Local::now();
        let in_three_days = now.with_timezone(&Utc) + chrono::Duration::days(3);
        for (until, clear, sent) in [
            (
                Some(in_three_days),
                ClearAfter::Kept(in_three_days),
                Some(in_three_days),
            ),
            (None, ClearAfter::Never, None),
        ] {
            let user = saved(until);
            let mut draft = StatusDraft::of_at(&user, now);
            assert_eq!(draft.clear, Some(clear));
            // A kept end is offered first, as "Bis …".
            let first = match clear {
                ClearAfter::Kept(_) => clear,
                _ => ClearAfter::Today,
            };
            assert_eq!(draft.choices()[0], first);
            draft.text = "Zurück am Montag".to_owned();
            let mut patch = ProfilePatch::default();
            draft.apply(&user, now, &mut patch);
            assert_eq!(patch.status_text.as_deref(), Some("Zurück am Montag"));
            assert_eq!(patch.status_emoji.as_deref(), Some("🌴"));
            assert_eq!(patch.status_until, Some(sent), "{until:?}");
        }
    }

    /// GEL-111: a status that ends while its editor is open is no edit, by
    /// the clock and by the server's word, whichever end it had. One edited
    /// before that stays and ends today, not at the end that has passed.
    #[test]
    fn a_status_that_ends_while_open_is_no_edit() {
        let morning = Local::now();
        let midnight = ClearAfter::Today.until(morning).expect("an end");
        let in_an_hour = morning.with_timezone(&Utc) + chrono::Duration::hours(1);
        for until in [midnight, in_an_hour] {
            let user = saved(Some(until));
            let mut taken_away = user.clone();
            taken_away.status_text = None;
            taken_away.status_emoji = None;
            taken_away.status_until = Some(None);
            let later = (until + chrono::Duration::seconds(1)).with_timezone(&Local);
            let loaded = StatusDraft::of_at(&user, morning);
            for account in [&user, &taken_away] {
                let fresh = StatusDraft::of_at(account, later);
                let mut draft = loaded.clone();
                draft.follow(&loaded, &fresh, later);
                assert!(!draft.changed(account, later), "{until}");
                assert_eq!(draft.text, "");

                let mut edited = loaded.clone();
                edited.text = "Im Bus".to_owned();
                edited.follow(&loaded, &fresh, later);
                let mut patch = ProfilePatch::default();
                edited.apply(account, later, &mut patch);
                assert_eq!(patch.status_text.as_deref(), Some("Im Bus"));
                assert_eq!(patch.status_until, Some(ClearAfter::Today.until(later)));
            }
        }
    }

    /// GEL-111: a saved status's end shows as "Bis …", or as "Heute" when it
    /// is the coming midnight; nothing edited sends nothing.
    #[test]
    fn the_saved_end_shows_and_alone_sends_nothing() {
        let now = Local::now();
        let midnight = ClearAfter::Today.until(now);
        let user = saved(midnight);
        let draft = StatusDraft::of_at(&user, now);
        assert_eq!(draft.clear, Some(ClearAfter::Today));
        assert_eq!(draft.choices(), ClearAfter::ALL.to_vec());
        let mut patch = ProfilePatch::default();
        draft.apply(&user, now, &mut patch);
        assert_eq!(patch, ProfilePatch::default());

        let later = now.with_timezone(&Utc) + chrono::Duration::days(2);
        let label = ClearAfter::Kept(later).label();
        assert!(
            label.starts_with("Bis ") || label.starts_with("Until "),
            "{label}"
        );
    }
}
