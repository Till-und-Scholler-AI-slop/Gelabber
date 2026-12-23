//! "Server übergeben" (web servers/TransferDialog.tsx, #519): the new owner
//! is searched for, or already named by the member's own actions (GEL-134),
//! and the server's name typed, before anything is sent. The account's
//! deletion dialog hands servers on with it too (GEL-291).

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2};
use gelabber_client::{Member, ServerDetail, State};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::typed_name;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::settings::controls;
use crate::screens::settings::{op_pending, settled};
use crate::screens::shell::overlays::picker::{self, PickerState, Row, RowIcon};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::field::{field_id, layout_unit, note_color};
use crate::widgets::{Avatar, Button, FormError, Modal};

/// The members' list in the dialog, with the name to type under it.
const LIST_MAX: f32 = 220.0;

/// Whether the server can be handed to `member`: not to its owner, nor to a
/// deactivated account or a bot, which the API refuses
/// (serverSettingsSections.ts `canReceive`).
pub(crate) fn can_receive(detail: &ServerDetail, member: &Member) -> bool {
    member.user_id != detail.server.owner_id && !member.deactivated && !member.bot
}

/// Who the server can be handed to.
pub(crate) fn candidates(detail: &ServerDetail) -> Vec<&Member> {
    detail
        .members
        .iter()
        .filter(|m| can_receive(detail, m))
        .collect()
}

/// A member as the dialog names them.
struct Candidate {
    id: Uuid,
    /// As shown in the server: the viewer's nickname, else the one there,
    /// else the account's name.
    name: String,
    handle: String,
    picture: Option<String>,
}

/// The candidates whose name, nickname or username holds `query`, by name
/// (web `membersNamed`).
fn named(s: &State, detail: &ServerDetail, query: &str) -> Vec<Candidate> {
    let query = picker::normalise(query);
    let mut found: Vec<Candidate> = candidates(detail)
        .into_iter()
        .filter(|m| {
            [
                m.name.as_str(),
                m.nickname.as_deref().unwrap_or_default(),
                s.shown_member(m).name,
                m.username.as_str(),
            ]
            .into_iter()
            .any(|name| picker::normalise(name).contains(&query))
        })
        .map(|m| candidate(s, m))
        .collect();
    found.sort_by_cached_key(|c| (picker::normalise(&c.name), c.id));
    found
}

fn candidate(s: &State, m: &Member) -> Candidate {
    let shown = s.shown_member(m);
    Candidate {
        id: m.user_id,
        name: shown.name.to_owned(),
        handle: format!("@{}", m.username),
        picture: shown.avatar_url.map(str::to_owned),
    }
}

/// The open dialog.
pub(crate) struct Dialog {
    /// The new owner; nobody until one is picked.
    to: Option<Uuid>,
    /// Opened from the member's own actions: nobody else to pick.
    fixed: bool,
    search: PickerState,
    typed: String,
    errors: FormErrors,
    /// The server has its new owner; see [`Self::transferred`].
    transferred: bool,
}

impl Dialog {
    /// The danger zone's: the new owner is searched for.
    pub(crate) fn search() -> Self {
        Self {
            to: None,
            fixed: false,
            search: PickerState::with_list_max(LIST_MAX),
            typed: String::new(),
            errors: FormErrors::default(),
            transferred: false,
        }
    }

    /// From the actions of `member`, who the server goes to.
    pub(crate) fn to(member: Uuid) -> Self {
        Self {
            to: Some(member),
            fixed: true,
            ..Self::search()
        }
    }

    /// Whether the dialog closed because the server has its new owner.
    pub(crate) fn transferred(&self) -> bool {
        self.transferred
    }

    /// Draws the dialog; false once it closes.
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        app: &mut AppCtx,
        detail: &ServerDetail,
    ) -> bool {
        let server = detail.server.id;
        let op = format!("transfer:{server}");
        match settled(app, &op) {
            Some(Ok(())) => {
                self.transferred = true;
                return false;
            }
            Some(Err(e)) => self
                .errors
                .from_failure(&Failure::from_api(&e), &["user_id"]),
            None => {}
        }
        let pending = op_pending(app, &op);
        // Nobody again when the one picked has left.
        let chosen = detail
            .members
            .iter()
            .find(|m| Some(m.user_id) == self.to && can_receive(detail, m))
            .map(|m| app.client.with_state(|s| candidate(s, m)));
        if self.fixed && chosen.is_none() && !pending {
            return false;
        }
        let output = Modal::new(("transfer-server", server), texts::transfer_title())
            .dirty(!self.typed.is_empty())
            .show(
                ctx,
                |ui| self.body(ui, app, detail, chosen.as_ref(), pending),
                None,
            );
        let (cancel, submit) = output.inner;
        if pending {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return true;
        }
        if cancel || output.close_requested {
            return false;
        }
        if submit && let Some(member) = chosen {
            self.errors = FormErrors::default();
            app.client.transfer_server(server, member.id);
        }
        true
    }

    /// What it means, the new owner, the server's name and the buttons:
    /// whether "Abbrechen" was pressed, and "Übergeben" with both given.
    fn body(
        &mut self,
        ui: &mut Ui,
        app: &AppCtx,
        detail: &ServerDetail,
        chosen: Option<&Candidate>,
        pending: bool,
    ) -> (bool, bool) {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let width = ui.available_width();
        typed_name::line(ui, texts::transfer_message(), controls::HINT, c.muted);
        ui.add_space(20.0);
        typed_name::line(ui, texts::transfer_member(), text::UI, c.text);
        ui.add_space(space::S1_5);
        match chosen {
            Some(member) => {
                if recipient(ui, app, member, !self.fixed && !pending) {
                    self.to = None;
                    self.errors.clear_field("user_id");
                }
            }
            None => self.search_field(ui, app, detail),
        }
        if let Some(error) = self.errors.field("user_id") {
            ui.add_space(space::S1_5);
            let block = Block::wrapped(ui, error, text::META, note_color(&theme, true), width);
            let at = Rect::from_min_size(
                ui.cursor().min,
                Vec2::new(width, layout_unit(block.height())),
            );
            block.paint(ui.painter(), at.min);
            let read = ui.interact(at, ui.scope_id().with("transfer-error"), Sense::hover());
            crate::widgets::announce(&read, egui::Role::Alert, error);
            ui.advance_cursor_after_rect(at);
        }
        ui.add_space(20.0);
        let name = &detail.server.name;
        let entered = typed_name::field(ui, &mut self.typed, name, self.fixed);
        let ready = chosen.is_some() && typed_name::matches(&self.typed, name);
        ui.add_space(20.0);
        if let Some(message) = &self.errors.form {
            ui.add(
                FormError::new(message)
                    .on(c.elevated)
                    .reference(self.errors.reference.as_deref()),
            );
            ui.add_space(20.0);
        }
        ui.allocate_ui_with_layout(
            Vec2::new(width, 36.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let submit = ui
                    .add(
                        Button::new(texts::transfer_submit())
                            .danger()
                            .disabled(!ready)
                            .pending(pending.then_some(texts::transfer_pending())),
                    )
                    .clicked();
                let cancel = ui.add(Button::new(common::cancel()).ghost()).clicked();
                (cancel, ready && (submit || entered))
            },
        )
        .inner
    }

    /// The search over the members; the one picked leads on to the name.
    fn search_field(&mut self, ui: &mut Ui, app: &AppCtx, detail: &ServerDetail) {
        let found = app
            .client
            .with_state(|s| named(s, detail, &self.search.query));
        let rows: Vec<Row> = found
            .iter()
            .map(|member| Row {
                label: member.name.clone(),
                detail: Some(member.handle.clone()),
                note: None,
                trailing: None,
                icon: RowIcon::Avatar {
                    id: Some(member.id),
                    name: member.name.clone(),
                    url: member.picture.clone(),
                    presence: None,
                },
                badge: gelabber_client::Badge::default(),
                checked: None,
                disabled: false,
            })
            .collect();
        let picked = picker::show(
            ui,
            app.images,
            "transfer-search",
            &mut self.search,
            texts::transfer_search(),
            texts::transfer_search(),
            &rows,
            texts::members_none_match(),
            false,
        );
        if let Some(i) = picked {
            self.to = Some(found[i].id);
            self.errors.clear_field("user_id");
            ui.memory_mut(|m| m.request_focus(field_id(typed_name::FIELD)));
        }
    }
}

/// `.transfer-recipient`: picture, name and username of the new owner, and
/// "Ändern" where another can be picked; true when it was pressed.
fn recipient(ui: &mut Ui, app: &AppCtx, member: &Candidate, change: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::hover());
    crate::widgets::announce(
        &response,
        egui::Role::Label,
        &format!("{} {}", member.name, member.handle),
    );
    ui.painter().rect_stroke(
        rect,
        corner(theme.radius.md),
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let picture = Rect::from_center_size(
        pos2(rect.left() + 13.0 + 16.0, rect.center().y),
        Vec2::splat(32.0),
    );
    Avatar::new(Some(member.id), &member.name)
        .image(member.picture.as_deref(), app.images)
        .paint(ui, picture);
    let mut right = rect.right() - 13.0;
    let mut pressed = false;
    if change {
        let button = Button::new(texts::transfer_change()).small();
        let w = button.natural_width(ui);
        let at = Rect::from_min_size(pos2(right - w, rect.center().y - 16.0), Vec2::new(w, 32.0));
        pressed = controls::place(ui, UiBuilder::new().max_rect(at), |ui| ui.add(button)).clicked();
        right = at.left() - 12.0;
    }
    let left = picture.right() + 12.0;
    let line = |style, color, s: &str| {
        crate::screens::shell::common::line(ui, s, style, color, (right - left).max(0.0))
    };
    let name = line(text::UI, c.text, &member.name);
    let handle = line(text::META, c.muted, &member.handle);
    let top = rect.center().y - (name.height() + handle.height()) / 2.0;
    name.paint(ui.painter(), pos2(left, top));
    handle.paint(ui.painter(), pos2(left, top + name.height()));
    pressed
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_role, click_section, launcher, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    const JONAS: &str = "00000000-0000-4000-8000-000000000038";
    const MIRA: &str = "00000000-0000-4000-8000-000000000039";
    const TOM: &str = "00000000-0000-4000-8000-00000000003a";

    fn member(id: &str, name: &str, role: &str) -> Value {
        json!({
            "user_id": id, "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
            "avatar_url": null,
            "role_ids": [], "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
            "accent_color": null, "avatar_decoration": null, "role": role
        })
    }

    /// Wohnzimmer with Lena as `role` and the `others` beside her; the
    /// bodies of transfer requests go into `sent`.
    fn api(role: &'static str, others: Vec<Value>, sent: Arc<Mutex<Vec<String>>>) -> FakeApi {
        FakeApi::start(true, move |method, path, body| {
            let detail = format!("/servers/{HOME}");
            match (method, path) {
                ("POST", p) if p == format!("{detail}/transfer") => {
                    sent.lock().push(body.to_owned());
                    let mut server = workspace("GET", "/servers")?.body[0].clone();
                    server["role"] = json!("member");
                    Some(Reply::json(server))
                }
                ("GET", "/servers") => {
                    let mut list = workspace(method, path)?.body;
                    list[0]["role"] = json!(role);
                    Some(Reply::json(list))
                }
                ("GET", p) if p == detail => {
                    let mut server = workspace(method, path)?.body;
                    server["role"] = json!(role);
                    server["permissions"] = match role {
                        "owner" => json!(["manage_server", "moderate_members"]),
                        _ => json!([]),
                    };
                    let members = server["members"].as_array_mut()?;
                    members.extend(others.iter().cloned());
                    Some(Reply::json(server))
                }
                _ => workspace(method, path),
            }
        })
    }

    fn route() -> String {
        format!("/s/{HOME}/settings")
    }

    /// Opens the danger zone's dialog.
    fn open_dialog(harness: &mut Harness<'_, Launcher>) {
        wait_for_label(harness, "Übergeben…");
        // Down the page first, as the scene does: a row out of view takes
        // no click.
        click_section(harness, "Gefahrenzone");
        click_role(harness, Role::Button, "Übergeben…");
        wait_for_label(harness, "Neuer Inhaber");
    }

    fn submit_waits(harness: &Harness<'_, Launcher>) -> bool {
        harness
            .get_by_role_and_label(Role::Button, "Übergeben")
            .accesskit_node()
            .is_disabled()
    }

    fn type_name(harness: &mut Harness<'_, Launcher>, name: &str) {
        let field = "Name des Servers zur Bestätigung";
        harness
            .get_by_role_and_label(Role::TextInput, field)
            .focus();
        harness.step();
        harness
            .get_by_role_and_label(Role::TextInput, field)
            .type_text(name);
        harness.step();
        harness.step();
    }

    /// Nobody is chosen at first. The search finds the new owner by their
    /// username, the name of the server is typed, and the dialog closes
    /// once the server has them (`transfer_server`).
    #[test]
    fn the_owner_hands_the_server_on() {
        let _config = TempConfig::new("transfer-owner");
        let sent = Arc::default();
        let mut gone = member(TOM, "Tom", "member");
        gone["deactivated"] = json!(true);
        let mut mira = member(MIRA, "Mira", "member");
        mira["username"] = json!("mm.1987");
        let others = vec![member(JONAS, "Jonas", "member"), mira, gone];
        let api = api("owner", others, Arc::clone(&sent));
        let mut harness = launcher(&api, &route());
        wait_for_label(&mut harness, "Übergeben…");
        harness.get_by_label("Ein anderes Mitglied wird Inhaber. Du bleibst Mitglied.");
        open_dialog(&mut harness);
        harness.get_by_role_and_label(Role::ListBoxOption, "Jonas");
        harness.get_by_role_and_label(Role::ListBoxOption, "Mira");
        // The server refuses a deactivated account.
        assert!(
            harness
                .query_by_role_and_label(Role::ListBoxOption, "Tom")
                .is_none()
        );
        type_name(&mut harness, "Wohnzimmer");
        assert!(submit_waits(&harness), "nobody is chosen yet");

        let search = harness.get_by_role_and_label(Role::TextInput, "Neuen Inhaber suchen");
        search.focus();
        harness.step();
        harness
            .get_by_role_and_label(Role::TextInput, "Neuen Inhaber suchen")
            .type_text("@mm.");
        wait_for(&mut harness, "the search", |h| {
            h.query_by_role_and_label(Role::ListBoxOption, "Jonas")
                .is_none()
        });
        click_role(&mut harness, Role::ListBoxOption, "Mira");
        wait_for_label(&mut harness, "Mira @mm.1987");
        assert!(!submit_waits(&harness));
        click_role(&mut harness, Role::Button, "Übergeben");
        let transfer = format!("POST /servers/{HOME}/transfer");
        wait_for(&mut harness, "the transfer", |_| api.saw(&transfer));
        let body: Value = serde_json::from_str(&sent.lock()[0]).expect("json body");
        assert_eq!(body, json!({ "user_id": MIRA }));
        wait_for(&mut harness, "the dialog to close", |h| {
            h.query_by_label("Neuer Inhaber").is_none()
        });
    }

    /// The owner starts from the member's row: the dialog names them and
    /// offers nobody else. A name in other letters is not the server's.
    #[test]
    fn a_members_row_hands_the_server_to_them() {
        let _config = TempConfig::new("transfer-row");
        let sent = Arc::default();
        let mut gone = member(TOM, "Tom", "member");
        gone["deactivated"] = json!(true);
        let others = vec![member(JONAS, "Jonas", "member"), gone];
        let api = api("owner", others, Arc::clone(&sent));
        let page = format!("{}#server-settings-mitglieder", route());
        let mut harness = launcher(&api, &page);
        wait_for_label(&mut harness, "Aktionen für Tom");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Aktionen für Tom");
        wait_for_label(&mut harness, "Auszeit …");
        assert!(harness.query_by_label("Besitz übertragen").is_none());
        harness.key_press(egui::Key::Escape);
        wait_until_idle(&mut harness);

        click_role(&mut harness, Role::Button, "Aktionen für Jonas");
        click_role(&mut harness, Role::Button, "Besitz übertragen");
        wait_for_label(&mut harness, "Jonas @jonas");
        assert!(harness.query_by_label("Neuen Inhaber suchen").is_none());
        assert!(harness.query_by_label("Ändern").is_none());
        type_name(&mut harness, "wohnzimmer");
        assert!(submit_waits(&harness));
        for _ in 0.."wohnzimmer".len() {
            harness.key_press(egui::Key::Backspace);
        }
        harness.step();
        type_name(&mut harness, " Wohnzimmer ");
        assert!(!submit_waits(&harness));
        click_role(&mut harness, Role::Button, "Übergeben");
        let transfer = format!("POST /servers/{HOME}/transfer");
        wait_for(&mut harness, "the transfer", |_| api.saw(&transfer));
        let body: Value = serde_json::from_str(&sent.lock()[0]).expect("json body");
        assert_eq!(body, json!({ "user_id": JONAS }));
    }

    /// Alone on the server, there is nobody to hand it to.
    #[test]
    fn without_another_member_the_row_waits_for_one() {
        let _config = TempConfig::new("transfer-alone");
        let api = api("owner", Vec::new(), Arc::default());
        let mut harness = launcher(&api, &route());
        wait_for_label(&mut harness, "Übergeben…");
        harness.get_by_label("Lade zuerst jemanden ein, dem du den Server übergeben kannst.");
        let open = harness.get_by_role_and_label(Role::Button, "Übergeben…");
        assert!(open.accesskit_node().is_disabled());
        harness.get_by_role_and_label(Role::Button, "Server löschen");
        // The deletion sentence is the row's hint, not the section's.
        harness.get_by_label(
            "Löscht Kanäle, Kategorien, Nachrichten, Einladungen und Mitgliedschaften endgültig.",
        );
    }

    /// Members only leave; the transfer row is the owner's.
    #[test]
    fn a_member_sees_no_transfer() {
        let _config = TempConfig::new("transfer-member");
        let api = api("member", Vec::new(), Arc::default());
        let mut harness = launcher(&api, &route());
        wait_for_label(&mut harness, "Server verlassen");
        assert!(harness.query_by_label("Übergeben…").is_none());
        assert!(harness.query_by_label("Server übergeben").is_none());
    }
}
