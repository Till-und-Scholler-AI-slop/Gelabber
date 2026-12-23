//! The dialogs of the rail's folders (GEL-192, web
//! components/RailFolderDialog.tsx): what a new one holds and is called, and
//! another name for one.

use egui::{Ui, vec2};
use gelabber_client::FOLDER_NAME_MAX;
use gelabber_i18n::{common as common_texts, shell};
use uuid::Uuid;

use super::order;
use crate::app::AppCtx;
use crate::screens::shell::overlays::confirm::check_row;
use crate::screens::shell::state::{self, Dialog};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Button, Modal, TextField};

/// The list of servers scrolls above this height.
const LIST_MAX: f32 = 240.0;

/// The folder as it is typed.
pub struct Edit {
    name: String,
    about: About,
}

enum About {
    /// A folder with this server and others.
    New {
        server: Uuid,
        chosen: Vec<Uuid>,
    },
    Rename(Uuid),
}

/// Asks for a new folder made from `server`.
pub(in crate::screens::shell) fn open_new(ctx: &egui::Context, server: Uuid) {
    open(
        ctx,
        String::new(),
        About::New {
            server,
            chosen: Vec::new(),
        },
    );
}

/// Asks for the folder's name, now `name`.
pub(in crate::screens::shell) fn open_rename(
    ctx: &egui::Context,
    folder: Uuid,
    name: Option<String>,
) {
    open(ctx, name.unwrap_or_default(), About::Rename(folder));
}

fn open(ctx: &egui::Context, name: String, about: About) {
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::RailFolder(Edit { name, about }));
    });
}

/// The dialog; false once it closes.
pub(in crate::screens::shell) fn dialog(ui: &mut Ui, app: &AppCtx, edit: &mut Edit) -> bool {
    let ctx = ui.ctx().clone();
    let (title, submit_label) = match edit.about {
        About::New { .. } => (shell::rail_folder_new(), shell::rail_folder_create()),
        About::Rename(_) => (shell::rail_folder_rename_title(), common_texts::save()),
    };
    let mut done = false;
    let output = Modal::new("rail-folder-dialog", title).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            let field = TextField::new("rail-folder-name", &mut edit.name)
                .label(shell::rail_folder_name())
                .hint(Some(shell::rail_folder_name_hint()))
                .autofocus(true)
                .char_limit(FOLDER_NAME_MAX)
                .show(ui);
            let mut submit = field.submitted;
            let mut possible = true;
            if let About::New { server, chosen } = &mut edit.about {
                servers(ui, app, *server, chosen);
                possible = !chosen.is_empty();
            }
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let button = Button::new(submit_label).primary().disabled(!possible);
                    submit |= ui.add(button).clicked();
                    done = ui
                        .add(Button::new(common_texts::cancel()).ghost())
                        .clicked();
                },
            );
            if submit && possible {
                save(ui.ctx(), app, edit);
                done = true;
            }
        },
        None,
    );
    !(output.close_requested || done)
}

/// The servers to put with `server`, `chosen` ones ticked.
fn servers(ui: &mut Ui, app: &AppCtx, server: Uuid, chosen: &mut Vec<Uuid>) {
    let c = Theme::of(ui.ctx()).c;
    let (name, others) = app.client.with_state(|s| {
        let others: Vec<(Uuid, String)> = s
            .servers
            .iter()
            .filter(|other| other.id != server)
            .map(|other| (other.id, other.name.clone()))
            .collect();
        let name = s.server(server).map(|own| own.name.clone());
        (name.unwrap_or_default(), others)
    });
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let legend = shell::rail_folder_with(&name);
        let block = Block::wrapped(ui, &legend, text::UI, c.text, ui.available_width());
        let (rect, response) = ui.allocate_exact_size(block.size(), egui::Sense::hover());
        crate::widgets::announce(&response, egui::Role::Label, &legend);
        block.paint(ui.painter(), rect.min);
        egui::ScrollArea::vertical()
            .id_salt("rail-folder-servers")
            .max_height(LIST_MAX)
            .show(ui, |ui| {
                let was = std::mem::take(chosen);
                for (id, name) in &others {
                    let mut on = was.contains(id);
                    check_row(ui, &format!("rail-folder-{id}"), name, &mut on, true);
                    if on {
                        chosen.push(*id);
                    }
                }
            });
    });
}

fn save(ctx: &egui::Context, app: &AppCtx, edit: &Edit) {
    let name = Some(edit.name.trim().to_owned()).filter(|name| !name.is_empty());
    match &edit.about {
        About::New { server, chosen } => {
            let servers: Vec<Uuid> = [*server]
                .into_iter()
                .chain(chosen.iter().copied())
                .collect();
            order::group(ctx, app.client, name, &servers);
        }
        About::Rename(folder) => order::relabel(app.client, *folder, |look| look.name = name),
    }
}
