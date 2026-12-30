//! The editor of an own theme (GEL-911), a view of its own: the piece of
//! chat in the theme's colours stands on top, its colours scroll under it,
//! and the way out is at the foot.

use egui::{Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{Theme as Stored, ThemeColors, ThemeGradient};
use gelabber_i18n::{Text, common, themes as texts};

use super::gallery::PanelState;
use super::preview::{self, Preview};
use super::send::SendDialog;
use super::{
    choice, definition_of, excerpt, export_theme, hex_of, save_theme, stored_gradient, stored_of,
    sync_state, version_of, with_gradient,
};
use crate::app::AppCtx;
use crate::gradient::{Angle, Area};
use crate::icons::Icon;
use crate::screens::settings::color_field::{self, ColorEdit};
use crate::screens::settings::controls::{self, Confirm, Named};
use crate::theme::{self, Theme, control, space};
use crate::widgets::{Button, IconButton, TextField, field, hairline_h, menu, menu_item};

/// The editor's colours; from [`OWN_SIDEBARS`] on those of the sidebars.
const COLORS: [Text; 10] = [
    texts::color_background,
    texts::color_panel,
    texts::color_surface,
    texts::color_rail,
    texts::color_text,
    texts::color_muted,
    texts::color_accent,
    texts::color_border,
    texts::color_sidebar_text,
    texts::color_sidebar_muted,
];
const OWN_SIDEBARS: usize = 8;
/// The three that make a theme, and those behind "Alle Farben".
const MAIN: [usize; 3] = [6, 0, 4];
const MORE: [usize; 5] = [1, 2, 3, 5, 7];

/// An own theme while it is edited.
pub(super) struct Edits {
    pub(super) theme: Stored,
    /// As it was opened.
    opened: Stored,
    /// It is not one of the account's yet.
    new: bool,
    /// The name takes the focus, all of it selected.
    name_first: bool,
    /// The fields of [`COLORS`], then of [`Area::ALL`].
    fields: [ColorEdit; COLORS.len() + Area::ALL.len()],
}

impl Edits {
    pub(super) fn new(theme: Stored, new: bool) -> Self {
        Self {
            opened: theme.clone(),
            theme,
            new,
            name_first: true,
            fields: Default::default(),
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.theme != self.opened
    }

    /// Takes the colours of `look`, and keeps the theme's name and id.
    fn recolor(&mut self, look: &theme::Definition) {
        let mut theme = stored_of(look);
        theme.id.clone_from(&self.theme.id);
        theme.name.clone_from(&self.theme.name);
        self.theme = theme;
        self.fields = Default::default();
    }
}

fn color_slot(c: &mut ThemeColors, i: usize) -> &mut String {
    match i {
        0 => &mut c.background,
        1 => &mut c.panel,
        2 => &mut c.surface,
        3 => &mut c.rail,
        4 => &mut c.text,
        5 => &mut c.muted,
        6 => &mut c.accent,
        7 => &mut c.border,
        8 => c.sidebar_text.get_or_insert_with(|| c.text.clone()),
        _ => c.sidebar_muted.get_or_insert_with(|| c.muted.clone()),
    }
}

/// `t` with its own sidebar text, starting from its text, or without.
fn with_own_sidebars(t: &mut Stored, own: bool) {
    let c = &mut t.colors;
    c.sidebar_text = own.then(|| c.text.clone());
    c.sidebar_muted = own.then(|| c.muted.clone());
    t.version = version_of(t);
}

/// Closes the editor, asking first where changes would be lost.
pub fn leave(ctx: &egui::Context, s: &mut PanelState) {
    if !s.draft_dirty() {
        s.drop_draft();
        preview::end_draft(ctx);
        return;
    }
    controls::ask(
        ctx,
        Confirm::danger(
            "theme-discard",
            texts::draft_discard_title(),
            Some(texts::draft_discard_message()),
            texts::draft_discard(),
        ),
    );
}

/// Draws the editor into `room`, the page under its header, `column` wide.
pub fn editor(ui: &mut Ui, app: &mut AppCtx, s: &mut PanelState, room: Rect, column: f32) {
    let ctx = ui.ctx().clone();
    s.over(&ctx, app);
    if let Some(true) = controls::answer(&ctx, "theme-discard") {
        s.drop_draft();
        preview::end_draft(&ctx);
    }
    let Some(mut edits) = s.edits.take() else {
        return;
    };
    let pad = ((room.width() - column) / 2.0).max(space::S4);
    let room = room.shrink2(vec2(pad, 0.0));
    let foot_h = control::MD + 2.0 * space::S3;
    let foot = Rect::from_min_max(pos2(room.left(), room.bottom() - foot_h), room.max);

    let top = Rect::from_min_size(
        room.min + vec2(0.0, space::S3),
        vec2(room.width(), excerpt::height(&ctx)),
    );
    if let Some(look) = definition_of(&edits.theme) {
        let mut above = ui.new_child(UiBuilder::new().max_rect(top));
        excerpt::show(&mut above, &look, true);
    }

    let under = Rect::from_min_max(
        pos2(room.left() - pad, top.bottom() + space::S2),
        pos2(room.right() + pad, foot.top()),
    );
    controls::scroll(ui, under, "theme-editor", None, |ui| {
        ui.add_space(space::S1);
        let at = pos2(room.left(), ui.cursor().top());
        let place = Rect::from_min_size(at, vec2(room.width(), f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(place));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        fields(&mut child, &mut edits);
        let bottom = child.min_rect().bottom() + space::S5;
        ui.advance_cursor_after_rect(Rect::from_min_max(
            pos2(under.left(), at.y),
            pos2(under.right(), bottom),
        ));
    });

    let sync = sync_state(&ctx, app);
    let blocked = sync.saving || !sync.ready;
    match footer(ui, foot, &edits, blocked, preview::shows_draft(&ctx)) {
        Some(Way::Save) => {
            if save_theme(&ctx, app, edits.theme.clone()) {
                preview::end(&ctx);
                return;
            }
            let why = sync_state(&ctx, app).error;
            app.toasts
                .error(why.as_deref().unwrap_or(common::not_saved()));
        }
        Some(Way::Cancel) => {
            s.edits = Some(edits);
            leave(&ctx, s);
            return;
        }
        Some(Way::TryOn) => {
            preview::show(&ctx, Preview::Draft(Box::new(edits.theme.clone())));
        }
        Some(Way::Export) => export_theme(&ctx, &named(&edits.theme)),
        Some(Way::Send) => s.sending = Some(SendDialog::new(named(&edits.theme))),
        Some(Way::Delete) => {
            let (id, name) = (edits.theme.id.clone(), edits.opened.name.clone());
            s.ask_delete(&ctx, &id, &name);
        }
        None => {}
    }
    // The app follows the edits while it shows them.
    let now = Preview::Draft(Box::new(edits.theme.clone()));
    if preview::shows_draft(&ctx) && preview::current(&ctx).as_ref() != Some(&now) {
        preview::show(&ctx, now);
    }
    s.edits = Some(edits);
}

/// `theme` under its name without the spaces around it.
fn named(theme: &Stored) -> Stored {
    Stored {
        name: theme.name.trim().to_owned(),
        ..theme.clone()
    }
}

enum Way {
    Save,
    Cancel,
    TryOn,
    Export,
    Send,
    Delete,
}

/// The foot of the editor: its menu on the left, the way out on the right.
fn footer(ui: &mut Ui, rect: Rect, edits: &Edits, blocked: bool, tried_on: bool) -> Option<Way> {
    let theme = Theme::of(ui.ctx());
    hairline_h(ui.painter(), &theme, rect.x_range(), rect.top());
    let unnamed = edits.theme.name.trim().is_empty();
    let unreadable = definition_of(&edits.theme).is_some_and(|d| !theme::can_save(&d));
    let mut way = None;
    let builder = UiBuilder::new()
        .max_rect(rect)
        .layout(egui::Layout::right_to_left(egui::Align::Center));
    controls::place(ui, builder, |ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        let save = Button::new(texts::editor_save())
            .primary()
            .needs(!unnamed)
            .disabled(blocked || unreadable);
        if ui.add(save).clicked() {
            way = Some(Way::Save);
        }
        if ui.add(Button::new(common::cancel()).ghost()).clicked() {
            way = Some(Way::Cancel);
        }
    });
    let at = Rect::from_center_size(
        pos2(rect.left() + control::MD / 2.0, rect.center().y),
        egui::Vec2::splat(control::MD),
    );
    let more = ui.add(IconButton::new(Icon::More, texts::editor_menu()).at(at));
    let picked = menu(ui, &more, |ui| {
        let mut picked = None;
        let mut entry = |ui: &mut Ui, label: &str, is: Way, danger: bool, off: bool| {
            let shown = ui
                .add_enabled_ui(!off, |ui| menu_item(ui, None, label, danger))
                .inner;
            let role = egui::accesskit::Role::MenuItem;
            ui.ctx()
                .accesskit_node_builder(shown.id, |node| node.set_role(role));
            if shown.clicked() {
                picked = Some(is);
            }
        };
        entry(ui, texts::action_try_on(), Way::TryOn, false, tried_on);
        entry(ui, texts::action_export(), Way::Export, false, unnamed);
        entry(ui, texts::action_send(), Way::Send, false, unnamed);
        if !edits.new {
            entry(ui, common::delete(), Way::Delete, true, blocked);
        }
        picked
    });
    way.or(picked)
}

fn fields(ui: &mut Ui, edits: &mut Edits) {
    contrast(ui, edits);
    let size = vec2(controls::SELECT, color_field::HEIGHT);
    controls::setting_row(ui, texts::editor_name(), size, |ui| {
        const NAME: &str = "theme-name";
        let name = TextField::new(NAME, &mut edits.theme.name)
            .name(texts::editor_name())
            .char_limit(60)
            .show(ui);
        if std::mem::take(&mut edits.name_first) {
            name.response.request_focus();
            select_all(ui.ctx(), field::field_id(NAME), &edits.theme.name);
        }
    });
    let modes = ["light", "dark"];
    let labels = [texts::mode_light(), texts::mode_dark()];
    let at = usize::from(edits.theme.mode != "light");
    if let Some(i) = controls::choice_row(ui, "theme-mode", texts::editor_mode(), &labels, at) {
        edits.theme.mode = modes[i].into();
    }
    let styles = ["clear", "soft", "terminal"];
    let labels = [
        texts::style_clear(),
        texts::style_soft(),
        texts::style_terminal(),
    ];
    let at = styles.iter().position(|style| *style == edits.theme.style);
    let at = at.unwrap_or(0);
    if let Some(i) = controls::choice_row(ui, "theme-style", texts::editor_style(), &labels, at) {
        edits.theme.style = styles[i].into();
    }
    for i in MAIN {
        color_row(ui, edits, i);
    }
    ui.add_space(space::S2);
    let random = Button::new(texts::action_random()).small();
    if ui.add(random).clicked()
        && let Some(look) = definition_of(&edits.theme)
    {
        edits.recolor(&theme::random_colors(look, dice()));
    }
    ui.add_space(space::S2);
    controls::fold(ui, "theme-colors", texts::editor_colors(), |ui| {
        for i in MORE {
            color_row(ui, edits, i);
        }
        let mut own = edits.theme.colors.sidebar_text.is_some();
        let name = texts::editor_sidebars();
        if controls::switch_row(ui, "theme-sidebars", name, &mut own, false) {
            with_own_sidebars(&mut edits.theme, own);
            edits.fields = Default::default();
        }
        if own {
            for i in OWN_SIDEBARS..COLORS.len() {
                color_row(ui, edits, i);
            }
        }
    });
    controls::fold(ui, "theme-gradients", texts::editor_gradients(), |ui| {
        for area in Area::ALL {
            gradient_rows(ui, edits, area);
        }
    });
}

fn select_all(ctx: &egui::Context, id: egui::Id, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(all));
    state.store(ctx, id);
}

/// What is hard to read in the theme, and the button that mends it.
fn contrast(ui: &mut Ui, edits: &mut Edits) {
    let Some(look) = definition_of(&edits.theme) else {
        return;
    };
    let mut lines = theme::contrast_issues(&look);
    let blocked = !theme::can_save(&look);
    if lines.is_empty() && !blocked {
        return;
    }
    if blocked {
        lines.push(texts::gradient_blocked());
    }
    let mut mend = false;
    choice::status_box(ui, "contrast", &lines.join("\n"), &mut |ui| {
        mend = ui.add(Button::new(texts::contrast_fix()).small()).clicked();
    });
    if mend {
        edits.recolor(&theme::fixed(look));
    }
}

/// A colour of the theme: its name, what picks it, and its value.
fn color_row(ui: &mut Ui, edits: &mut Edits, i: usize) {
    let label = COLORS[i]();
    let size = vec2(color_field::WIDTH, color_field::HEIGHT);
    let slot = color_slot(&mut edits.theme.colors, i);
    let field = &mut edits.fields[i];
    controls::setting_row(ui, label, size, |ui| {
        color_field::show(ui, &format!("theme-{i}"), label, slot, field);
    });
}

/// The switch for a gradient on `area`, and while it is on its second colour
/// and its direction.
fn gradient_rows(ui: &mut Ui, edits: &mut Edits, area: Area) {
    let (label, from) = match area {
        Area::Background => (texts::gradient_background(), texts::color_background()),
        Area::Sidebar => (texts::gradient_sidebar(), texts::color_panel()),
        Area::Accent => (texts::gradient_accent(), texts::color_accent()),
    };
    let Some(look) = definition_of(&edits.theme) else {
        return;
    };
    let flat = look.is_high_contrast();
    let stored = edits.theme.gradients.as_ref();
    let mut gradient = stored
        .and_then(|g| stored_gradient(g, area))
        .filter(|_| !flat)
        .cloned();
    let at = COLORS.len() + area as usize;
    let mut on = gradient.is_some();
    let named = Named::new(label).hint(flat.then(texts::gradient_high_contrast));
    let id = ("theme-gradient", area as usize);
    if controls::switch_row(ui, id, named, &mut on, flat) {
        gradient = on.then(|| {
            let first = theme::first_gradient(&look.colors, area);
            ThemeGradient {
                to: hex_of(first.to),
                angle: first.angle.degrees(),
            }
        });
        edits.fields[at] = ColorEdit::default();
        with_gradient(&mut edits.theme, area, gradient.clone());
    }
    let open = gradient.is_some();
    let fold = egui::Id::unique(("gelabber-theme-gradient-rows", at));
    // On its way shut it still shows what it had.
    let kept = fold.with("kept");
    let Some(mut shown) = gradient.or_else(|| ui.data(|d| d.get_temp(kept))) else {
        return;
    };
    let before = shown.clone();
    crate::widgets::unfold(ui, fold, open, |ui| {
        controls::indented(ui, space::S4, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let to = texts::gradient_to(from);
            let named = Named {
                label: texts::gradient_second(),
                ..Named::new(&to)
            };
            let size = vec2(color_field::WIDTH, color_field::HEIGHT);
            let field = &mut edits.fields[at];
            controls::setting_row(ui, named, size, |ui| {
                color_field::show(ui, &format!("theme-{at}"), &to, &mut shown.to, field);
            });
            let options = Angle::ALL.map(|a| (a.degrees().to_string(), a.label().to_owned()));
            let mut chosen = shown.angle.to_string();
            let angle = texts::gradient_angle(from);
            let size = vec2(color_field::WIDTH, color_field::HEIGHT);
            controls::setting_row(ui, texts::gradient_direction(), size, |ui| {
                controls::select_named(ui, id, Some(&angle), &options, &mut chosen);
            });
            shown.angle = chosen.parse().unwrap_or(shown.angle);
        });
    });
    if open && shown != before {
        with_gradient(&mut edits.theme, area, Some(shown.clone()));
    }
    ui.data_mut(|d| d.insert_temp(kept, shown));
}

/// Five random numbers from 0 up to 1.
fn dice() -> [f64; 5] {
    let id = uuid::Uuid::new_v4();
    let b = id.as_bytes();
    // Not the bytes that hold the id's version and variant.
    [
        [b[0], b[1]],
        [b[2], b[3]],
        [b[4], b[5]],
        [b[10], b[11]],
        [b[12], b[13]],
    ]
    .map(|pair| f64::from(u16::from_be_bytes(pair)) / 65536.0)
}
