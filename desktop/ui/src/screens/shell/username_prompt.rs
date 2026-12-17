//! "Wähle deinen Benutzernamen" (GEL-269): the one-time dialog of an account
//! whose username the server made up. The answer, a typed one or keeping the
//! current one, is saved with the account, so the dialog comes back on no
//! device.

use std::cell::Cell;

use egui::Ui;
use gelabber_i18n::{auth, common, settings as texts};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message};
use crate::screens::auth::form_error;
use crate::screens::settings::settled;
use crate::text;
use crate::theme::{Theme, space};
use crate::username::{USERNAME_MAX, normalise, validate};
use crate::widgets::{Button, Modal, TextField, modal};

#[derive(Default)]
pub struct State {
    /// Whose username it asks for.
    account: Option<Uuid>,
    open: bool,
    typed: String,
    errors: FormErrors,
    saving: bool,
    /// Closed with the current one. Should the server not have heard of it,
    /// the dialog comes back with the next start.
    kept: bool,
}

/// Shows the dialog once the workspace is there and while `ready` (no call,
/// as for the notice after an update), and not over another dialog. A v0.21
/// server sends no username, so there is nothing to ask (remove in v0.23).
pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State, ready: bool) {
    let ctx = ui.ctx().clone();
    let asked = app.client.with_state(|st| {
        let me = st.me().filter(|_| st.bootstrapped)?;
        Some((me.id, me.username_to_pick()?.to_owned()))
    });
    let Some((account, current)) = asked else {
        *s = State::default();
        return;
    };
    if s.account != Some(account) {
        *s = State {
            account: Some(account),
            typed: current.clone(),
            ..State::default()
        };
    }
    if !ready || s.kept || (!s.open && modal::any_open(&ctx)) {
        s.open = false;
        return;
    }
    s.open = true;
    if s.saving
        && let Some(result) = settled(app, "username")
    {
        s.saving = false;
        if let Err(error) = result {
            s.errors
                .from_failure(&Failure::from_api(&error), &["username"]);
        }
    }
    let (save, keep) = (Cell::new(false), Cell::new(false));
    let saving = s.saving;
    let output = Modal::new("username-prompt", auth::username_prompt_title()).show(
        &ctx,
        |ui| {
            let c = Theme::of(ui.ctx()).c;
            ui.spacing_mut().item_spacing.y = 0.0;
            let message = auth::username_prompt_text();
            let shown = text::label(ui, message, text::BODY, c.muted);
            crate::widgets::announce(&shown, egui::Role::Label, message);
            ui.add_space(space::S5);
            let field = TextField::new("username-prompt", &mut s.typed)
                .label(auth::field_label_username())
                .autofocus(true)
                // And an "@" typed before it.
                .char_limit(USERNAME_MAX + 1)
                .error(s.errors.field("username"))
                .alert(true)
                .show(ui);
            if field.response.changed() {
                s.errors.clear_field("username");
            }
            if s.errors.form.is_some() {
                ui.add_space(space::S5);
                form_error(ui, &s.errors);
            }
            if field.submitted {
                save.set(true);
            }
        },
        Some(&mut |ui: &mut Ui| {
            // "Behalten" first in the Tab order, the pair at the right end.
            let label = auth::username_prompt_keep(&current);
            let saving_label = saving.then_some(texts::profile_saving());
            let width = |label: &str, style: text::TextStyle| {
                let color = Theme::of(ui.ctx()).c.text;
                text::Block::single(ui, label, style, color).width() + 34.0
            };
            let total = width(&label, text::UI)
                + 8.0
                + width(
                    saving_label.unwrap_or(common::save()),
                    text::UI.weight(600.0),
                );
            ui.allocate_ui_with_layout(
                egui::vec2(total, 36.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let button = Button::new(&label).ghost().disabled(saving);
                    if ui.add(button).clicked() {
                        keep.set(true);
                    }
                    let button = Button::new(common::save()).primary().pending(saving_label);
                    if ui.add(button).clicked() {
                        save.set(true);
                    }
                },
            );
        }),
    );
    // A save on its way is neither sent twice nor taken back.
    if s.saving {
        return;
    }
    if save.get() {
        match validate(&s.typed) {
            Some(code) => s
                .errors
                .set_fields(vec![("username", field_message("username", code))]),
            None => {
                s.errors = FormErrors::default();
                s.saving = true;
                let typed = normalise(&s.typed);
                if typed == current {
                    app.client.keep_username();
                } else {
                    app.client.pick_username(typed);
                }
            }
        }
    } else if keep.get() || output.close_requested {
        s.kept = true;
        app.client.keep_username();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, account, click_role, launcher, lena, lena_without_username, wait_for,
        wait_for_label, wait_until_idle,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{input, type_into};

    type Shared<T> = Arc<Mutex<T>>;

    const TITLE: &str = "Wähle deinen Benutzernamen";

    /// Lena's account with a username the server made up.
    fn unchosen() -> Value {
        let mut user = lena();
        user["username"] = "lena.4821".into();
        user["username_chosen"] = false.into();
        user
    }

    /// The API of an account that another device can change too: the account
    /// and the PATCHes sent to it. "vergeben" is taken.
    fn api(user: Value) -> (FakeApi, Shared<Value>, Shared<Vec<Value>>) {
        let user = Arc::new(Mutex::new(user));
        let patches: Shared<Vec<Value>> = Arc::default();
        let (current, sent) = (user.clone(), patches.clone());
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) != ("PATCH", "/me") {
                return account(&current.lock(), method, path);
            }
            let patch: Value = serde_json::from_str(body).expect("json");
            sent.lock().push(patch.clone());
            if patch["username"] == "vergeben" {
                return Some(Reply::status(
                    422,
                    json!({"error": "validation_failed", "message": "x",
                           "fields": {"username": "taken"}}),
                ));
            }
            let mut user = current.lock();
            if patch["username"].is_string() {
                user["username"] = patch["username"].clone();
            }
            user["username_chosen"] = true.into();
            Some(Reply::json(user.clone()))
        });
        (api, user, patches)
    }

    type Page<'a> = egui_kittest::Harness<'a, crate::Launcher>;

    fn shown(h: &Page<'_>) -> bool {
        h.query_all_by_label(TITLE).next().is_some()
    }

    fn wait_for_the_prompt(h: &mut Page<'_>) {
        wait_for(h, "the dialog", shown);
    }

    /// Nothing asks again at the next start.
    fn assert_not_asked_again(api: &FakeApi) {
        let mut h = launcher(api, "/");
        wait_until_idle(&mut h);
        assert!(!shown(&h), "asked again");
    }

    #[test]
    fn a_made_up_username_is_asked_for_once() {
        let _config = TempConfig::new("username-prompt-save");
        let (api, _, patches) = api(unchosen());
        let mut h = launcher(&api, "/");
        wait_for_the_prompt(&mut h);
        let name = |h: &Page<'_>| input(h, "Benutzername").accesskit_node().value();
        assert_eq!(name(&h).as_deref(), Some("lena.4821"));
        for _ in 0.."lena.4821".len() {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(3);
        assert_eq!(name(&h).unwrap_or_default(), "");

        // Refusals are said at the field and leave the dialog open.
        type_into(&mut h, "Benutzername", "vergeben");
        click_role(&mut h, Role::Button, "Speichern");
        wait_for(&mut h, "the refusal", |h| {
            input(h, "Benutzername")
                .accesskit_node()
                .description()
                .as_deref()
                == Some("Dieser Benutzername ist vergeben.")
        });
        type_into(&mut h, "Benutzername", "_1");
        click_role(&mut h, Role::Button, "Speichern");
        wait_for(&mut h, "the dialog gone", |h| !shown(h));
        assert_eq!(
            *patches.lock(),
            [
                json!({"username": "vergeben"}),
                json!({"username": "vergeben_1"})
            ]
        );
        assert_not_asked_again(&api);
    }

    #[test]
    fn escape_and_the_button_keep_the_username() {
        for escape in [true, false] {
            let _config = TempConfig::new("username-prompt-keep");
            let (api, _, patches) = api(unchosen());
            let mut h = launcher(&api, "/");
            wait_for_the_prompt(&mut h);
            if escape {
                h.key_press(egui::Key::Escape);
            } else {
                click_role(&mut h, Role::Button, "@lena.4821 behalten");
            }
            wait_for(&mut h, "the username kept", |h| {
                !shown(h) && !patches.lock().is_empty()
            });
            assert_eq!(*patches.lock(), [json!({"username_chosen": true})]);
            assert_not_asked_again(&api);
        }
    }

    /// The dialog was open here while another device picked a username:
    /// closing it must not take that one back.
    #[test]
    fn keeping_leaves_a_username_picked_elsewhere() {
        let _config = TempConfig::new("username-prompt-elsewhere");
        let (api, user, patches) = api(unchosen());
        let mut h = launcher(&api, "/");
        wait_for_the_prompt(&mut h);
        {
            let mut user = user.lock();
            user["username"] = "lena".into();
            user["username_chosen"] = true.into();
        }
        h.key_press(egui::Key::Escape);
        wait_for(&mut h, "the answer sent", |_| !patches.lock().is_empty());
        wait_until_idle(&mut h);
        assert!(!shown(&h));
        assert_eq!(user.lock()["username"], "lena");
    }

    /// A chosen one is not asked about, nor is a v0.21 server's account,
    /// which has none (remove in v0.23).
    #[test]
    fn a_chosen_or_missing_username_is_not_asked_for() {
        for user in [lena(), lena_without_username()] {
            let _config = TempConfig::new("username-prompt-none");
            let (api, _, _) = api(user);
            assert_not_asked_again(&api);
        }
    }

    #[test]
    fn the_dialog_waits_for_the_end_of_a_call() {
        let _config = TempConfig::new("username-prompt-call");
        let (api, _, _) = api(unchosen());
        let mut h = launcher(&api, "/");
        let call =
            |h: &mut Page<'_>, state| h.state_mut().app().expect("app").call().set_state(state);
        let connected = gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(crate::app::testkit::HOME.parse().unwrap()),
            channel: Some(uuid::Uuid::from_u128(0xb1)),
            ..gelabber_call::CallState::default()
        };
        call(&mut h, connected);
        wait_for_label(&mut h, "Verlassen");
        wait_until_idle(&mut h);
        assert!(!shown(&h), "over a call");
        call(&mut h, gelabber_call::CallState::default());
        wait_for_the_prompt(&mut h);
    }
}
