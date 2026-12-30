//! `FormField` + `Input` and `PasswordField` (components/ui/FormField.tsx,
//! Input.tsx, PasswordField.tsx; `.ui-form-field`, `.ui-field`,
//! `.ui-password` in ui.css): label, a 37px field (32 on what floats, under
//! a small muted label), then the error or the hint underneath.

use egui::text::LayoutJob;
use egui::{
    Frame, Id, Margin, Rect, Response, Sense, StrokeKind, TextBuffer, TextEdit, Ui, UiBuilder,
    Vec2, pos2,
};

use super::{IconButton, field_border, field_focus_ring, snap};
use crate::icons::Icon;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner, space};

/// The search row of a menu or dialog, with the line under it.
pub const SEARCH: f32 = 46.0;
/// Beside its magnifier, which stands over the icons of the rows.
pub const SEARCH_SIDE: f32 = 14.0;

/// How high a field of one line is.
pub fn field_height(theme: &Theme) -> f32 {
    if theme.floats {
        control::FLOAT_FIELD
    } else {
        37.0
    }
}

/// The words over a field: on what floats they are small and muted.
pub fn label_look(theme: &Theme) -> (text::TextStyle, egui::Color32) {
    if theme.floats {
        (text::GROUP, theme.c.muted)
    } else {
        (text::UI, theme.c.text)
    }
}

/// The words over a field that its caller draws, and the gap under them.
pub fn label(ui: &mut Ui, words: &str) -> Response {
    let (style, color) = label_look(&Theme::of(ui.ctx()));
    let block = Block::wrapped(ui, words, style, color, ui.available_width());
    let shown = text::show(ui, &block);
    super::announce(&shown, egui::Role::Label, words);
    shown
}

/// What a field reports after a frame.
pub struct FieldOutput {
    /// The text edit's response (focus, `changed()`, `lost_focus()`).
    pub response: Response,
    /// Enter was pressed in the field: submit the form.
    pub submitted: bool,
    /// The whole field, label to hint.
    pub rect: Rect,
}

/// A labelled single-line input. `id` is the HTML id (`email`,
/// `password`, …): it keys focus, so forms can focus a field by name.
#[must_use]
pub struct TextField<'a> {
    text: &'a mut String,
    id: Id,
    label: Option<&'a str>,
    /// The name of a field whose label is drawn by its caller.
    name: Option<&'a str>,
    hint: Option<&'a str>,
    error: Option<&'a str>,
    placeholder: Option<&'a str>,
    password: bool,
    autofocus: bool,
    disabled: bool,
    char_limit: Option<usize>,
    alert: bool,
    invalid: bool,
    search: bool,
    /// Kept free at the end, for what its caller puts into the field.
    room: f32,
    bare: Option<TextStyle>,
}

impl<'a> TextField<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, text: &'a mut String) -> Self {
        Self {
            text,
            id: field_id(id),
            label: None,
            name: None,
            hint: None,
            error: None,
            placeholder: None,
            password: false,
            autofocus: false,
            disabled: false,
            char_limit: None,
            alert: false,
            invalid: false,
            search: false,
            room: 0.0,
            bare: None,
        }
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// The field's accessible name when its caller draws the label (the
    /// `<label for>` of a field laid out apart from it).
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    /// The muted line under the field, shown while there is no error.
    pub fn hint(mut self, hint: Option<&'a str>) -> Self {
        self.hint = hint;
        self
    }

    /// The error under the field; also turns the border red.
    pub fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    /// The red border of an error whose text its caller draws apart from
    /// the field (a narrow field in a row).
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Announces the error as an alert: for a form whose one field carries
    /// the form's error (there is no `FormError` summary to announce it).
    pub fn alert(mut self, alert: bool) -> Self {
        self.alert = alert;
        self
    }

    /// The search over a list in a menu or dialog: a row from edge to edge
    /// with a magnifier and a line under it, no box of its own.
    pub fn search(mut self) -> Self {
        self.search = true;
        self
    }

    /// Leaves `width` at the end of the field to its caller.
    pub fn room(mut self, width: f32) -> Self {
        self.room = width;
        self
    }

    pub fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = Some(placeholder);
        self
    }

    /// A `PasswordField`: masked, with the "Passwort anzeigen" toggle.
    pub fn password(mut self) -> Self {
        self.password = true;
        self
    }

    /// `autoFocus`: takes focus the first time it is shown.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Without a box, in letters of `style`: a heading written where it will
    /// stand. Its placeholder names it.
    pub fn bare(mut self, style: TextStyle) -> Self {
        self.bare = Some(style);
        self
    }

    /// `maxLength`.
    pub fn char_limit(mut self, limit: usize) -> Self {
        self.char_limit = Some(limit);
        self
    }

    pub fn show(self, ui: &mut Ui) -> FieldOutput {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let width = ui.available_width();
        let top = ui.cursor().min;
        let mut y = top.y;

        if let Some(label) = self.label {
            // A label can be a server's question (GEL-150), over many lines.
            let (style, color) = label_look(&theme);
            let block = Block::wrapped(ui, label, style, color, width);
            let rect =
                Rect::from_min_size(pos2(top.x, y), Vec2::new(block.width(), block.height()));
            block.paint(ui.painter(), rect.min);
            // Clicking the <label> focuses its input; Tab passes it by.
            let label_response = ui.interact(rect, self.id.with("label"), Sense::CLICK);
            if label_response.clicked() {
                ui.memory_mut(|m| m.request_focus(self.id));
            }
            y += layout_unit(block.height()) + space::S1_5;
        }

        let height = match self.bare {
            Some(style) => style.line_px() + 16.0,
            None => field_height(&theme),
        };
        let mut field_rect = Rect::from_min_size(pos2(top.x, y), Vec2::new(width, height));
        if self.search {
            field_rect.set_height(SEARCH);
            field_rect = super::float::span(ui, field_rect);
        }
        let shown_key = self.id.with("shown");
        // A new form is a new <input>: the last one's undo steps (a password
        // typed before sign-in) and "Passwort anzeigen" do not carry over.
        if mounted(ui.ctx(), self.id.with("mount")) {
            if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), self.id) {
                state.clear_undoer();
                state.store(ui.ctx(), self.id);
            }
            ui.data_mut(|d| d.remove::<bool>(shown_key));
        }
        let shown = self.password && ui.data(|d| d.get_temp::<bool>(shown_key)).unwrap_or(false);
        let masked = self.password && !shown;

        let autofocus_now = self.autofocus && mounted(ui.ctx(), self.id.with("autofocus"));
        if autofocus_now {
            ui.memory_mut(|m| m.request_focus(self.id));
        }

        // Paint the box first; the text edit draws its text on top.
        let painter = ui.painter().clone();
        let box_rect = snap(ui.ctx(), field_rect);
        let focused = ui.memory(|m| m.has_focus(self.id));
        let f = theme.field;
        let invalid = self.error.is_some() || self.invalid;
        let border = field_border(&theme, focused, invalid);
        if self.search {
            let icon = Rect::from_center_size(
                pos2(
                    field_rect.left() + SEARCH_SIDE + 10.0,
                    field_rect.center().y - 0.5,
                ),
                Vec2::splat(18.0),
            );
            crate::icons::paint_centered(&painter, Icon::Search, icon, 18.0, c.muted);
            if y > ui.max_rect().top() + 1.0 {
                super::hairline_h(&painter, &theme, field_rect.x_range(), field_rect.top());
            }
            let line = field_rect.bottom() - 1.0;
            super::hairline_h(&painter, &theme, field_rect.x_range(), line);
        } else if self.bare.is_none() {
            painter.rect(
                box_rect,
                corner(f.radius),
                if self.disabled { c.surface } else { f.bg },
                super::line(ui.ctx(), border),
                StrokeKind::Inside,
            );
            if focused {
                field_focus_ring(&painter, box_rect, f.radius, &theme, invalid);
            }
        }

        let side = if self.bare.is_some() { 0.0 } else { 11.0 };
        let right_pad = if self.password { 48.0 } else { side };
        let style = match self.bare {
            Some(style) => style,
            None if self.search => text::SEARCH,
            None => text::BODY,
        };
        let color = if self.disabled { c.subtle } else { c.text };
        let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _wrap: f32| {
            let shown_text = if masked {
                std::iter::repeat_n('•', buf.as_str().chars().count()).collect()
            } else {
                buf.as_str().to_owned()
            };
            let mut job = LayoutJob::single_section(shown_text, style.format(color));
            job.keep_trailing_whitespace = true;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let mut inner = field_rect.shrink(1.0);
        inner.max.x -= self.room;
        let (left, above, below) = match (self.search, theme.floats) {
            (true, _) => (SEARCH_SIDE as i8 + 29, 10, 11),
            (_, true) if self.bare.is_none() => (side as i8, 5, 4),
            _ => (side as i8, 7, 7),
        };
        let mut edit = TextEdit::singleline(self.text)
            .id(self.id)
            .frame(Frame::NONE.inner_margin(Margin {
                left,
                right: right_pad as i8,
                top: above,
                bottom: below,
            }))
            .desired_width(inner.width())
            .min_size(inner.size())
            .align(egui::Align2::LEFT_TOP)
            .text_color(color)
            // Besides the bullets: no copying, no plain text for AccessKit or the IME.
            .password(masked)
            .layouter(&mut layouter)
            .interactive(!self.disabled);
        if let Some(limit) = self.char_limit {
            edit = edit.char_limit(limit);
        }
        if let Some(placeholder) = self.placeholder {
            // The typed text's line box, so both sit on one baseline.
            edit = edit.hint_text(LayoutJob::single_section(
                placeholder.to_owned(),
                style.format(c.subtle),
            ));
        }
        // Apart from the column: a search is wider than what follows it.
        let mut place = ui.new_child(UiBuilder::new().max_rect(inner));
        let output = edit.show(&mut place);
        let response = output.response.response.accessible_name(
            self.label
                .or(self.name)
                .or(self.placeholder)
                .unwrap_or_default(),
        );
        // The click that opened this field (a menu item, a dialog button)
        // ends in this frame and egui surrenders focus on it; take it back.
        if autofocus_now && !response.has_focus() {
            response.request_focus();
        }
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if response.hovered() && !self.disabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }

        if self.password {
            let toggle_rect = Rect::from_min_size(
                pos2(field_rect.right() - 44.0, field_rect.top()),
                Vec2::new(44.0, field_rect.height()),
            );
            let title = if shown {
                gelabber_i18n::chat::password_hide()
            } else {
                gelabber_i18n::chat::password_show()
            };
            let toggle = ui.add(
                IconButton::new(if shown { Icon::EyeOff } else { Icon::Eye }, title)
                    .icon_size(18.0)
                    .pressed(shown)
                    .plain()
                    .at(toggle_rect),
            );
            if toggle.clicked() {
                ui.data_mut(|d| d.insert_temp(shown_key, !shown));
            }
        }

        y = field_rect.bottom();
        // "Feststelltaste ist an" under a focused password field.
        if self.password && caps_lock(ui, self.id, response.has_focus()) {
            y += space::S1_5;
            let block = Block::single(
                ui,
                gelabber_i18n::chat::password_caps_lock(),
                text::META,
                c.warning,
            );
            let row = Rect::from_min_size(
                pos2(top.x, y),
                Vec2::new(14.0 + space::S1_5 + block.width(), block.height()),
            );
            crate::icons::paint(
                ui.painter(),
                Icon::Warning,
                pos2(row.left(), row.center().y - 7.0),
                14.0,
                c.warning,
            );
            block.paint(
                ui.painter(),
                pos2(row.left() + 14.0 + space::S1_5, row.top()),
            );
            let hint = ui.interact(row, self.id.with("caps"), Sense::hover());
            super::announce(
                &hint,
                egui::Role::Label,
                gelabber_i18n::chat::password_caps_lock(),
            );
            y += layout_unit(block.height());
        }
        let note = self
            .error
            .map(|e| (e, c.danger))
            .or(self.hint.map(|h| (h, c.muted)));
        if let Some((note, color)) = note {
            // The field's description, as aria-describedby on the web.
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_description(note));
            y += space::S1_5;
            let block = Block::wrapped(ui, note, text::META, color, width);
            block.paint(ui.painter(), pos2(top.x, y));
            if self.alert && self.error.is_some() {
                let rect = Rect::from_min_size(pos2(top.x, y), block.size());
                let alert = ui.interact(rect, self.id.with("alert"), Sense::hover());
                super::announce(&alert, egui::Role::Alert, note);
            }
            y += layout_unit(block.height());
        }
        let rect = Rect::from_min_max(top, pos2(top.x + width, y));
        ui.advance_cursor_after_rect(rect);
        FieldOutput {
            response,
            submitted,
            rect,
        }
    }
}

/// Whether Caps Lock is on while the field has focus. egui has no lock
/// state (getModifierState), so it follows the key and what it types: a
/// letter whose case goes against Shift means it is on. Leaving the field
/// forgets it, as the web's onBlur does.
fn caps_lock(ui: &Ui, id: Id, focused: bool) -> bool {
    let key = id.with("caps-lock");
    if !focused {
        ui.data_mut(|d| d.remove::<bool>(key));
        return false;
    }
    let mut on = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    ui.input(|i| {
        for event in &i.events {
            match event {
                egui::Event::Key {
                    key: egui::Key::CapsLock,
                    pressed: true,
                    repeat: false,
                    ..
                } => on = !on,
                egui::Event::Text(typed) => {
                    if let Some(letter) = typed.chars().rev().find(|c| c.is_alphabetic()) {
                        let shift = i.modifiers.shift;
                        if letter.is_uppercase() != letter.is_lowercase() {
                            on = letter.is_uppercase() != shift;
                        }
                    }
                }
                _ => {}
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(key, on));
    on
}

/// Starts a new mount for every field: the app calls it when the location
/// changes, so `autoFocus` fires again like a remounted React page.
pub fn remount(ctx: &egui::Context) {
    ctx.data_mut(|d| *d.get_temp_mut_or_default::<u64>(Id::unique("gelabber-mount-epoch")) += 1);
}

/// True on the first frame `key` is shown in this mount: after a
/// [`remount`], or when it was not shown on the previous frame (a modal).
pub fn mounted(ctx: &egui::Context, key: Id) -> bool {
    let epoch = ctx.data(|d| d.get_temp::<u64>(Id::unique("gelabber-mount-epoch")));
    let frame = ctx.cumulative_frame_nr();
    let seen = ctx.data(|d| d.get_temp::<(Option<u64>, u64)>(key));
    ctx.data_mut(|d| d.insert_temp(key, (epoch, frame)));
    !seen.is_some_and(|(e, f)| e == epoch && f + 1 >= frame)
}

/// The egui id of the field with HTML id `id`.
pub fn field_id(id: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::unique(("gelabber-field", id))
}

/// Blink stores lengths in 1/64 px, rounding line boxes down.
pub fn layout_unit(px: f32) -> f32 {
    (px * 64.0).floor() / 64.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autofocus_fires_once_per_mount() {
        let ctx = egui::Context::default();
        let key = Id::unique("probe");
        let frame = |show: bool| {
            let mut fired = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                fired = show.then(|| mounted(ui.ctx(), key));
            });
            // No renderer here takes the font atlas upload.
            output.textures_delta.clear();
            fired
        };
        assert_eq!(frame(true), Some(true));
        assert_eq!(frame(true), Some(false));
        // Hidden for a frame (a closed modal): the next showing is a mount.
        assert_eq!(frame(false), None);
        assert_eq!(frame(true), Some(true));
        // Navigating away and back without a gap still remounts.
        remount(&ctx);
        assert_eq!(frame(true), Some(true));
        assert_eq!(frame(true), Some(false));
    }

    /// A password typed, submitted and dropped with its form (sign-in,
    /// sign-out) is not back on Strg+Z, and the field opens masked again.
    #[test]
    fn a_new_form_forgets_the_old_password() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut h = Harness::builder()
            .with_size(egui::vec2(400.0, 200.0))
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            })
            .build_ui_state(
                |ui, (text, show): &mut (String, bool)| {
                    if *show {
                        TextField::new("password", text)
                            .label("Passwort")
                            .password()
                            .show(ui);
                    }
                },
                (String::new(), true),
            );
        h.run();
        h.get_by_label("Passwort anzeigen").click();
        h.run();
        ui_focus(&h.ctx);
        h.run();
        h.get_by_label("Passwort").type_text("geheim");
        h.run();
        // egui keeps an undo point once the text stood still for a second.
        h.run_steps(90);
        assert_eq!(h.state().0, "geheim");
        // The form goes (signed in), a new one comes (signed out).
        *h.state_mut() = (String::new(), false);
        h.run_steps(2);
        h.state_mut().1 = true;
        h.run_steps(2);
        ui_focus(&h.ctx);
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(2);
        assert_eq!(h.state().0, "", "the old password came back");
        h.get_by_label("Passwort anzeigen");
        assert!(h.query_by_label("Passwort verbergen").is_none());
    }

    fn ui_focus(ctx: &egui::Context) {
        ctx.memory_mut(|m| m.request_focus(field_id("password")));
    }
}
