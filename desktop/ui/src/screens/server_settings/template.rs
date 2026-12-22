//! Server settings "Vorlagen" (GEL-142, web pages/ServerTemplate.tsx): the
//! owner saves the server's structure as a link, syncs it with the server
//! or deletes it. Before each save a dialog shows what goes into the link
//! and names the channels not every member sees, as whoever has the link
//! does see them.

use egui::{Rect, Sense, Ui, Vec2};
use gelabber_client::{ApiError, OwnTemplate, ServerTemplate};
use gelabber_i18n::{common, server_settings as texts, servers};
use uuid::Uuid;

use super::{Load, medium_date_time};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::rules::{Failure, FormErrors};
use crate::screens::layout_preview;
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::shell::dialogs::link_box;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Button, ButtonVariant, FormError, InlineStatus, Modal};

/// `.settings-form`: max-width 560.
const FORM_WIDTH: f32 = 560.0;
/// The key of the question before the link is deleted.
const DELETE: &str = "template-delete";
/// How long "Kopiert" stands on the button.
const COPIED_SECS: f64 = 1.5;

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Template {
    own: Option<Result<OwnTemplate, ApiError>>,
    load: Load<OwnTemplate>,
    dialog: Option<Dialog>,
    delete: Load<()>,
    copied_at: Option<f64>,
    status: Status,
}

/// The dialog before a save.
struct Dialog {
    /// The server has a link: the save brings it up to date.
    sync: bool,
    save: Load<ServerTemplate>,
    errors: FormErrors,
}

fn reload(app: &AppCtx, s: &mut Template, server: Uuid) {
    let http = app.client.http().clone();
    s.load = Some(Pending::spawn(app.client, async move {
        http.own_template(server).await
    }));
}

/// Reads the link once the page opens, for whom it `shows`, and takes the
/// answers.
pub(super) fn poll_loads(ui: &Ui, app: &mut AppCtx, s: &mut Template, server: Uuid, shows: bool) {
    if !shows {
        return;
    }
    if s.own.is_none() && s.load.is_none() {
        reload(app, s, server);
    }
    if let Some(result) = poll(&mut s.load) {
        s.own = Some(result);
    }
    if let Some(dialog) = &mut s.dialog
        && let Some(result) = poll(&mut dialog.save)
    {
        match result {
            Ok(saved) => {
                let message = if dialog.sync {
                    texts::template_synced()
                } else {
                    texts::template_created()
                };
                s.status.success(ui, message);
                if let Some(Ok(own)) = &mut s.own {
                    own.template = Some(saved);
                }
                s.dialog = None;
            }
            Err(e) => dialog.errors.from_failure(&Failure::from_api(&e), &[]),
        }
    }
    if controls::answer(ui.ctx(), DELETE) == Some(true) && s.delete.is_none() {
        let http = app.client.http().clone();
        s.delete = Some(Pending::spawn(app.client, async move {
            http.delete_template(server).await
        }));
    }
    match poll(&mut s.delete) {
        Some(Ok(())) => {
            if let Some(Ok(own)) = &mut s.own {
                own.template = None;
            }
            s.status.success(ui, texts::template_deleted());
        }
        Some(Err(e)) => app
            .toasts
            .failure(texts::template_delete_failed(), None, &e),
        None => {}
    }
}

/// The section's body under its heading.
pub(super) fn section(ui: &mut Ui, app: &AppCtx, s: &mut Template, server: Uuid) {
    let link = match &s.own {
        None => {
            controls::hint(ui, servers::template_loading());
            return;
        }
        Some(Err(_)) => {
            let pending = s.load.is_some();
            if crate::widgets::load_error(ui, texts::template_load_failed(), pending) && !pending {
                reload(app, s, server);
            }
            return;
        }
        Some(Ok(own)) => own.template.clone(),
    };
    if let Some(link) = &link {
        let width = ui.available_width().min(FORM_WIDTH);
        link_row(ui, app, s, &link.code, width);
        ui.add_space(8.0);
        let updated = texts::template_updated(&medium_date_time(link.updated_at));
        let hint = controls::hint(ui, &updated);
        let read = ui.interact(hint, ui.scope_id().with("template-updated"), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Label, &updated);
        ui.add_space(12.0);
    }
    let mut save = false;
    controls::row(ui, 12.0, 36.0, |ui| {
        if link.is_some() {
            save = ui.add(Button::new(texts::template_sync())).clicked();
            let delete = Button::new(texts::template_delete())
                .variant(ButtonVariant::DangerOutline)
                .disabled(s.delete.is_some());
            if ui.add(delete).clicked() {
                controls::ask(
                    ui.ctx(),
                    Confirm::danger(
                        DELETE,
                        texts::template_delete_title(),
                        Some(texts::template_delete_message()),
                        texts::template_delete(),
                    ),
                );
            }
        } else {
            save = ui.add(Button::new(texts::template_create())).clicked();
        }
        if let Some((message, tone)) = s.status.current(ui) {
            ui.add(InlineStatus::new(Some(&message), tone));
        }
    });
    if save {
        // The dialog lists the server as it is now, not as this page read it.
        reload(app, s, server);
        s.dialog = Some(Dialog {
            sync: link.is_some(),
            save: None,
            errors: FormErrors::default(),
        });
    }
}

/// The link, and "Link kopieren" beside it.
fn link_row(ui: &mut Ui, app: &AppCtx, s: &mut Template, code: &str, width: f32) {
    let color = Theme::of(ui.ctx()).c.text;
    let link = app.client.http().template_link(code);
    let now = ui.input(|i| i.time);
    let copied = s.copied_at.is_some_and(|at| now - at < COPIED_SECS);
    let label = texts::template_copy();
    // Wide enough for its icon; the same width while it says "Kopiert".
    let button_w = Block::single(ui, label, text::UI, color).width() + 34.0 + 24.0;
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
    let field = Rect::from_min_size(row.min, Vec2::new(width - button_w - 8.0, 36.0));
    link_box(ui, field, &link);
    let read = ui.interact(field, ui.scope_id().with("template-link"), Sense::hover());
    crate::widgets::announce(
        &read,
        egui::Role::Label,
        &format!("{}: {link}", texts::template_link_label()),
    );
    let at = Rect::from_min_max(egui::pos2(field.right() + 8.0, row.top()), row.max);
    let button = Button::new(if copied { common::copied() } else { label })
        .icon(if copied { Icon::Check } else { Icon::Copy })
        .width(button_w);
    if ui.put(at, button).clicked() {
        if crate::screens::chat::clipboard::copy(ui.ctx(), &link) {
            s.copied_at = Some(now);
            s.status.clear();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(COPIED_SECS));
        } else {
            s.status.error(ui, texts::template_copy_failed());
        }
    }
}

/// The dialog before a save, while it is open.
pub(super) fn dialog(ctx: &egui::Context, app: &AppCtx, s: &mut Template, server: Uuid) {
    let Some(dialog) = &mut s.dialog else {
        return;
    };
    let (title, submit) = if dialog.sync {
        (texts::template_sync_title(), texts::template_sync())
    } else {
        (texts::template_create(), texts::template_create())
    };
    let loading = s.load.is_some();
    let pending = dialog.save.is_some();
    let (mut retry, mut cancel, mut save) = (false, false, false);
    let output = Modal::new(("template", server), title).show(
        ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            let layout = match &s.own {
                _ if loading => {
                    controls::hint(ui, servers::template_loading());
                    return;
                }
                Some(Ok(own)) => &own.layout,
                _ => {
                    retry = crate::widgets::load_error(ui, texts::template_load_failed(), false);
                    return;
                }
            };
            let color = Theme::of(ui.ctx()).c.text;
            let contents = texts::template_contents();
            let shown = text::label(ui, contents, text::BODY, color);
            crate::widgets::announce(&shown, egui::Role::Label, contents);
            let limited = layout.limited_names();
            if !limited.is_empty() {
                layout_preview::limited(ui, texts::template_limited(), &limited);
            }
            layout_preview::boxed(ui, layout);
            let errors = &dialog.errors;
            if let Some(message) = errors.field("template").or(errors.form.as_deref()) {
                ui.add(FormError::new(message).reference(errors.reference.as_deref()));
            }
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let button = Button::new(submit)
                        .primary()
                        .pending(pending.then_some(texts::template_saving()));
                    save = ui.add(button).clicked() && !pending;
                    cancel = ui.add(Button::new(common::cancel()).ghost()).clicked();
                },
            );
        },
        None,
    );
    if save {
        dialog.errors = FormErrors::default();
        let (http, sync) = (app.client.http().clone(), dialog.sync);
        dialog.save = Some(Pending::spawn(app.client, async move {
            if sync {
                http.sync_template(server).await
            } else {
                http.create_template(server).await
            }
        }));
    }
    if retry {
        reload(app, s, server);
    }
    if cancel || output.close_requested {
        s.dialog = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use super::DELETE;
    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_last, click_role, film_night, launcher, member_workspace,
        v029_session, wait_for, wait_for_label, wait_for_text, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::settings::controls;

    const CREATE: &str = "Vorlagenlink erstellen";
    const LIMITED: &str =
        "Wer den Link hat, sieht auch die Namen dieser eingeschränkten Kanäle und Kategorien:";

    /// Wohnzimmer with [`film_night`]'s structure, keeping its link as the
    /// server does.
    fn api() -> FakeApi {
        let link: Arc<Mutex<Value>> = Arc::default();
        FakeApi::start(true, move |method, path, _| {
            if path != format!("/servers/{HOME}/template") {
                return workspace(method, path);
            }
            let mut link = link.lock();
            let day = match method {
                "POST" => "01",
                "PUT" => "02",
                "DELETE" => {
                    *link = Value::Null;
                    return Some(Reply::json(Value::Null));
                }
                _ => {
                    let own = json!({"template": *link, "layout": film_night()});
                    return Some(Reply::json(own));
                }
            };
            *link = json!({
                "code": "k7xm2pqrstuv", "created_at": "2026-12-01T12:00:00Z",
                "updated_at": format!("2026-12-{day}T12:00:00Z"),
            });
            Some(Reply::json(link.clone()))
        })
    }

    /// The dialog lists the limited channels before anything is saved; the
    /// link is then there to copy, to sync and to delete.
    #[test]
    fn the_owner_makes_syncs_and_deletes_the_link() {
        let _config = TempConfig::new("server-template");
        let api = api();
        let path = format!("/servers/{HOME}/template");
        let page = format!("/s/{HOME}/settings#server-settings-vorlagen");
        let mut h = launcher(&api, &page);
        click_role(&mut h, Role::Button, CREATE);
        wait_for_label(&mut h, LIMITED);
        h.get_by_label("regie");
        assert!(!api.saw(&format!("POST {path}")));
        click_last(&mut h, Role::Button, CREATE);
        wait_for_text(&mut h, "/template/k7xm2pqrstuv");
        wait_for_text(&mut h, "Stand vom 01.12.2026");

        click_role(&mut h, Role::Button, "Abgleichen");
        wait_for_label(&mut h, LIMITED);
        assert!(!api.saw(&format!("PUT {path}")));
        click_last(&mut h, Role::Button, "Abgleichen");
        wait_for_text(&mut h, "Stand vom 02.12.2026");

        click_role(&mut h, Role::Button, "Löschen");
        wait_for(&mut h, "the question", |h| controls::asking(&h.ctx));
        assert!(!api.saw(&format!("DELETE {path}")));
        controls::answer_for_test(&h.ctx, DELETE, true);
        wait_for_label(&mut h, CREATE);
    }

    /// A v0.29 server has no template links (remove in v0.31).
    #[test]
    fn only_the_owner_has_the_section_and_not_on_v029() {
        let _config = TempConfig::new("server-template-hidden");
        let member = FakeApi::start(true, |method, path, _| member_workspace(method, path));
        let old = FakeApi::start(true, |method, path, _| {
            v029_session(method, path).or_else(|| workspace(method, path))
        });
        for api in [member, old] {
            let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
            wait_for_label(&mut h, "Gefahrenzone");
            wait_until_idle(&mut h);
            assert!(h.query_by_label("Vorlagen").is_none());
            assert!(!api.saw(&format!("GET /servers/{HOME}/template")));
        }
    }
}
