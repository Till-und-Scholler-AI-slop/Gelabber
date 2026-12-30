//! "Themes" (GEL-911): every theme there is, the own ones first, then the
//! light and the dark ones. A click takes one for the whole app; what else
//! can be done with one is in its menu.

use egui::{Id, Rect, Ui, pos2, vec2};
use gelabber_client::Theme as Stored;
use gelabber_i18n::{common, themes as texts};

use super::choice::{self, Grid, Tile, sync_box, tiles};
use super::editor::Edits;
use super::send::SendDialog;
use super::{
    DESKTOP, Op, active, can_create, change, copy_theme, export_theme, import_theme, preview,
    resolve, set_own_theme, stored_of, sync_state,
};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::settings::controls::{self, Confirm, Picked, Status};
use crate::text::{self, Block};
use crate::theme::{Mode, Theme, control, space};
use crate::widgets::{Button, IconButton, link, menu, menu_item};

#[derive(Default)]
pub struct PanelState {
    /// The own theme in the editor, which is a view of its own.
    pub(super) edits: Option<Edits>,
    /// Why a file could not be imported.
    notice: Status,
    importing: Option<Picked>,
    /// The theme the open question "delete?" names: another device can
    /// change the choice under it.
    deleting: Option<String>,
    pub(super) sending: Option<SendDialog>,
}

impl PanelState {
    /// The editor is open.
    pub fn editing(&self) -> bool {
        self.edits.is_some()
    }

    pub fn draft_dirty(&self) -> bool {
        self.edits.as_ref().is_some_and(Edits::dirty)
    }

    pub fn drop_draft(&mut self) {
        self.edits = None;
    }

    pub(super) fn open(&mut self, theme: Stored, new: bool) {
        self.notice.clear();
        self.edits = Some(Edits::new(theme, new));
    }

    /// Asks whether to delete the own theme `id`.
    pub(super) fn ask_delete(&mut self, ctx: &egui::Context, id: &str, name: &str) {
        self.deleting = Some(id.to_owned());
        controls::ask(
            ctx,
            Confirm::danger(
                "theme-delete",
                texts::delete_title(name),
                None,
                common::delete(),
            ),
        );
    }

    /// What was asked and what is open over the page, here and in the editor.
    pub(super) fn over(&mut self, ctx: &egui::Context, app: &mut AppCtx) {
        if let Some(yes) = controls::answer(ctx, "theme-delete")
            && let Some(id) = self.deleting.take().filter(|_| yes)
        {
            let own = super::own_theme(ctx, &sync_state(ctx, app).doc);
            if change(ctx, app, Op::Delete(id.clone())) {
                if own.as_ref() == Some(&id) {
                    set_own_theme(ctx, None);
                }
                preview::end(ctx);
                self.drop_draft();
            }
        }
        if let Some(dialog) = &mut self.sending
            && !dialog.show(ctx, app)
        {
            self.sending = None;
        }
    }
}

/// What the menu of a theme offers.
#[derive(Clone, Copy)]
enum Act {
    Edit,
    Copy,
    Export,
    Send,
    Delete,
}

/// The least width of a tile, and the most of them in a row.
const LEAST: f32 = 180.0;
const MOST: usize = 4;
/// How high its picture is.
const PICTURE: f32 = 88.0;

/// Settings page "Themes".
pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut PanelState) {
    let ctx = ui.ctx().clone();
    imported(ui, s);
    s.over(&ctx, app);
    let sync = sync_state(&ctx, app);
    let doc = sync.doc.clone();
    let blocked = sync.saving || !sync.ready;
    let full = blocked || !can_create(&doc);

    sync_box(ui, app, &sync);
    let (new, import) = own_heading(ui, doc.custom_themes.is_empty(), full);
    if new {
        let shown = resolve(&ctx, &doc, &active(&ctx, &doc));
        s.open(copy_theme(&shown), true);
    }
    if import && s.importing.is_none() {
        let title = texts::action_import_label();
        s.importing = Some(controls::pick_file(&ctx, title, &["*.json"]));
    }
    let width = ui.available_width();
    s.notice.ui(ui, width);

    let mut groups: Vec<(&str, Option<&str>, Vec<Tile>)> = vec![
        ("light", Some(texts::mode_light()), Vec::new()),
        ("dark", Some(texts::mode_dark()), Vec::new()),
    ];
    let mut own = Vec::new();
    for (group, mode) in groups.iter_mut().zip([Mode::Light, Mode::Dark]) {
        let of_mode = choice::themes_of(&ctx, &doc, mode);
        let (custom, rest): (Vec<_>, Vec<_>) = of_mode.into_iter().partition(is_own);
        own.extend(custom);
        group.2 = rest;
    }
    if !own.is_empty() {
        groups.insert(0, ("own", None, own));
    }
    let per_row = ((width + choice::GAP) / (LEAST + choice::GAP)).floor() as usize;
    let mut asked = None;
    for (id, title, of_group) in &groups {
        if let Some(title) = title {
            ui.add_space(space::S5);
            controls::group_legend(ui, title);
        }
        ui.add_space(space::S2);
        let grid = Grid {
            id,
            per_row: per_row.clamp(2, MOST),
            picture: PICTURE,
            name: text::UI,
            beside_name: control::XS + space::S1,
            disabled: !sync.ready && !sync.saving,
        };
        let is_chosen = |id: &str| choice::chosen(&ctx, &doc, id);
        let hit = tiles(ui, grid, of_group, is_chosen, |ui, rect, i, tile| {
            let act = tile_menu(ui, rect, &of_group[i], tile, (blocked, full));
            if let Some(act) = act {
                asked = Some((act, of_group[i].id.clone(), of_group[i].look.clone()));
            }
        });
        if let Some(i) = hit.taken.filter(|_| sync.ready) {
            choice::take(&ctx, app, &doc, &of_group[i]);
        }
        ui.add_space(space::S2);
    }
    if let Some((act, id, look)) = asked {
        match act {
            Act::Edit => s.open(stored_of(&look), false),
            Act::Copy => s.open(copy_theme(&look), true),
            Act::Export => export_theme(&ctx, &stored_of(&look)),
            Act::Send => s.sending = Some(SendDialog::new(stored_of(&look))),
            Act::Delete => s.ask_delete(&ctx, &id, &look.name),
        }
    }
    credit(ui);
}

fn is_own(tile: &Tile) -> bool {
    tile.id != DESKTOP && tile.id.starts_with("custom-")
}

/// A chosen file: into the editor, or why not.
fn imported(ui: &Ui, s: &mut PanelState) {
    let Some(slot) = &s.importing else { return };
    let Some(file) = slot.lock().take() else {
        return;
    };
    s.importing = None;
    let Some((bytes, _)) = file else { return };
    match import_theme(&bytes) {
        Ok(theme) => s.open(theme, true),
        Err(e) => s.notice.error(ui, e),
    }
}

/// "Eigene" with the ways to one: the heading over the own themes, or that
/// there are none. Whether a new one or a file was asked for.
fn own_heading(ui: &mut Ui, none: bool, full: bool) -> (bool, bool) {
    let mut asked = (false, false);
    if none {
        controls::hint(ui, texts::gallery_empty());
    } else {
        controls::group_legend(ui, texts::filter_own());
    }
    ui.add_space(space::S2);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
        let new = Button::new(texts::action_new())
            .icon(Icon::Plus)
            .small()
            .disabled(full);
        asked.0 = ui.add(new).clicked();
        let import = Button::new(texts::action_import()).small().disabled(full);
        asked.1 = ui.add(import).clicked();
    });
    ui.add_space(space::S2);
    asked
}

/// The "…" at the end of a tile's name, there for the pointer and the focus
/// and on the chosen theme, and the menu it and a right click open.
fn tile_menu(
    ui: &mut Ui,
    rect: Rect,
    tile: &Tile,
    response: &egui::Response,
    (blocked, full): (bool, bool),
) -> Option<Act> {
    let id = response.id.with("more");
    // The button's own id, from the frame that drew it last.
    let button: Option<Id> = ui.data(|d| d.get_temp(id));
    let in_use = button.is_some_and(|button| {
        let open = ui.data(|d| d.get_temp(button.with("menu"))) == Some(true);
        open || ui.memory(|m| m.has_focus(button))
    });
    let over = ui.rect_contains_pointer(rect);
    let asked = response.secondary_clicked();
    if !(over || in_use || asked || response.has_focus()) {
        return None;
    }
    const SIDE: f32 = control::XS;
    let at = Rect::from_min_size(
        pos2(rect.right() - SIDE, rect.top() + PICTURE + 1.0),
        vec2(SIDE, SIDE),
    );
    let label = texts::menu_label(&tile.look.name);
    let more = ui
        .scope_builder(egui::UiBuilder::new().max_rect(at).id_salt(id), |ui| {
            ui.add(IconButton::new(Icon::More, &label).at(at))
        })
        .inner;
    ui.data_mut(|d| {
        d.insert_temp(id, more.id);
        if asked {
            d.insert_temp(more.id.with("menu"), true);
        }
    });
    let own = is_own(tile);
    menu(ui, &more, |ui| {
        let mut act = None;
        let mut entry = |ui: &mut Ui, label: &str, is: Act, danger: bool, off: bool| {
            let shown = ui
                .add_enabled_ui(!off, |ui| menu_item(ui, None, label, danger))
                .inner;
            let role = egui::accesskit::Role::MenuItem;
            ui.ctx()
                .accesskit_node_builder(shown.id, |node| node.set_role(role));
            if shown.clicked() {
                act = Some(is);
            }
        };
        if own {
            entry(ui, texts::action_edit(), Act::Edit, false, blocked);
        }
        entry(ui, texts::action_copy(), Act::Copy, false, full);
        entry(ui, texts::action_export(), Act::Export, false, false);
        entry(ui, texts::action_send(), Act::Send, false, false);
        if own {
            entry(ui, common::delete(), Act::Delete, true, blocked);
        }
        act
    })
}

/// Whose palettes these are.
fn credit(ui: &mut Ui) {
    let c = Theme::of(ui.ctx()).c;
    ui.add_space(space::S6);
    let style = controls::HINT;
    let mut rich = text::Rich::new(style);
    let mut linked = None;
    let words = gelabber_i18n::pieces(texts::footnote_credit());
    for (i, piece) in words.into_iter().enumerate() {
        if piece.tag.is_some() {
            linked = Some(i);
        }
        rich = rich.push(piece.text, style, c.muted);
    }
    let rich: Block = rich.wrap(ui.available_width()).layout(ui);
    let at = ui.cursor().min;
    text::show(ui, &rich);
    if let Some(r) = linked.and_then(|i| rich.section_rect(at, i)) {
        link::underline(ui.painter(), style, r.top(), r.left(), r.right(), c.muted);
        let id = Id::unique("gelabber-omarchy");
        if crate::widgets::Link::interact(ui, r, id, "Omarchy").clicked() {
            const THEMES: &str = "https://github.com/omacom/omarchy/tree/quattro/themes";
            crate::platform::open_link(ui.ctx(), THEMES);
        }
    }
}
