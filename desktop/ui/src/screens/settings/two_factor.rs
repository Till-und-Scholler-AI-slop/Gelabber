//! Sicherheit → Anmeldung → "Authenticator-App" (pages/TwoFactor.tsx): the
//! row sets two-factor sign-in up, makes new recovery codes and turns it
//! off again. Also the code field of the changes that ask for one
//! ([`StepUpCode`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Color32, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{ApiError, AuthProvider, RecoveryCodes, SignInMethods, TotpSetup};
use gelabber_i18n::{app::submit_cooldown, settings as texts};
use qrcodegen::{QrCode, QrCodeEcc};

use super::controls::{self, RowButton, Status, action_row_buttons};
use super::sign_in::{
    Request, confirm_flow, dialog_actions, dialog_error, reauth_note, signed_in_afresh,
};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message, format_day};
use crate::screens::auth::oidc::{self, Flow, poll_flow};
use crate::task::{Pending, poll};
use crate::text;
use crate::theme::{Theme, corner};
use crate::widgets::{Button, ButtonVariant, Modal, TextField, copy_button};

/// The gap of a dialog's column.
const GAP: f32 = 20.0;

// ---------------------------------------------------------- step-up code

/// The two-factor code of a change that asks for one only while two-factor
/// sign-in is on (web `useStepUpCode`).
#[derive(Default)]
pub(super) struct StepUpCode {
    asked: bool,
    value: String,
}

impl StepUpCode {
    pub fn new(methods: Option<&SignInMethods>) -> Self {
        Self {
            asked: methods.is_some_and(SignInMethods::two_factor_on),
            value: String::new(),
        }
    }

    /// The server asked: it was turned on elsewhere meanwhile.
    pub fn note(&mut self, failure: &Failure) {
        self.asked |= failure.fields.contains_key("code");
    }

    pub fn is_asked(&self) -> bool {
        self.asked
    }

    pub fn is_dirty(&self) -> bool {
        !self.value.is_empty()
    }

    /// The error of a field left empty.
    pub fn missing(&self) -> Option<(&'static str, String)> {
        (self.asked && self.value.trim().is_empty())
            .then(|| ("code", field_message("code", "required")))
    }

    /// What the request sends; nothing while no code is asked.
    pub fn sent(&self) -> Option<String> {
        self.asked.then(|| self.value.trim().to_owned())
    }

    /// The field, while a code is asked. True when Enter was pressed in it.
    pub fn show(&mut self, ui: &mut Ui, errors: &mut FormErrors) -> bool {
        self.asked
            && code_field(
                ui,
                "step_up_code",
                texts::security_two_factor_code(),
                Some(texts::security_two_factor_code_hint()),
                false,
                &mut self.value,
                errors,
            )
    }
}

/// `CodeField` and the gap under it. True when Enter was pressed in it.
fn code_field(
    ui: &mut Ui,
    id: &str,
    label: &str,
    hint: Option<&str>,
    autofocus: bool,
    value: &mut String,
    errors: &mut FormErrors,
) -> bool {
    let field = TextField::new(id, value)
        .label(label)
        .hint(hint)
        .autofocus(autofocus)
        .error(errors.field("code"))
        .show(ui);
    if field.response.changed() {
        errors.clear_field("code");
    }
    ui.add_space(GAP);
    field.submitted
}

// ------------------------------------------------------------------- row

#[derive(Default)]
pub(super) struct TwoFactorRow {
    status: Status,
    dialog: Option<Box<Dialog>>,
}

enum Dialog {
    /// "Einrichten", step 1: the password, or for an account without one a
    /// recent sign-in. A stolen session must not lock the owner out.
    Confirm(ConfirmStep),
    /// Step 2: the app scans the QR code and answers with its first code.
    Scan(ScanStep),
    /// Step 3, and the end of "Neue Codes".
    Codes(CodesStep),
    NewCodes(CodeForm<RecoveryCodes>),
    TurnOff(CodeForm<SignInMethods>),
}

/// What a dialog's frame comes to.
enum Next {
    Stay,
    Close,
    Go(Box<Dialog>),
}

/// What the row changed, for the section.
pub(super) enum Change {
    /// The methods as the server answered them.
    Methods(SignInMethods),
    /// They have to be read again: the date and the codes left.
    Stale,
}

/// The row: nothing while the server offers no two-factor sign-in and the
/// account has none.
pub(super) fn row(
    ui: &mut Ui,
    app: &mut AppCtx,
    row: &mut TwoFactorRow,
    methods: &SignInMethods,
    provider: Option<&AuthProvider>,
) -> Option<Change> {
    let two_factor = methods.two_factor.as_ref()?;
    if !two_factor.available && two_factor.since.is_none() && row.dialog.is_none() {
        return None;
    }
    let (hint, buttons) = match two_factor.since {
        None => (
            texts::security_two_factor_off().to_owned(),
            vec![RowButton::new(texts::security_two_factor_set_up())],
        ),
        Some(since) => (
            texts::security_two_factor_on(
                &format_day(since),
                two_factor.recovery_codes_left.into(),
            ),
            vec![
                RowButton::new(texts::security_two_factor_new_codes()),
                RowButton::new(texts::security_two_factor_turn_off()),
            ],
        ),
    };
    let status = row.status.current(ui);
    let clicked = action_row_buttons(
        ui,
        texts::security_two_factor(),
        &[],
        &hint,
        status.as_ref().map(|(m, t)| (m.as_str(), *t)),
        &buttons,
    );
    if let Some(button) = clicked {
        row.status.clear();
        let dialog = match (two_factor.since, button) {
            (None, _) => Dialog::Confirm(ConfirmStep::default()),
            (Some(_), 0) => Dialog::NewCodes(CodeForm::default()),
            (Some(_), _) => Dialog::TurnOff(CodeForm::default()),
        };
        row.dialog = Some(Box::new(dialog));
    }

    let mut change = None;
    let next = match row.dialog.as_deref_mut()? {
        Dialog::Confirm(step) => confirm_dialog(ui, app, step, methods.password, provider),
        Dialog::Scan(step) => scan_dialog(ui, app, step, &mut change),
        Dialog::Codes(step) => codes_dialog(ui, app, step),
        Dialog::NewCodes(form) => new_codes_dialog(ui, app, form, &mut change),
        Dialog::TurnOff(form) => turn_off_dialog(ui, app, form, &mut change),
    };
    match next {
        Next::Stay => {}
        Next::Close => row.dialog = None,
        Next::Go(dialog) => row.dialog = Some(dialog),
    }
    if matches!(change, Some(Change::Methods(_))) {
        row.status
            .success(ui, texts::security_two_factor_turned_off());
    }
    change
}

pub(super) fn lead(ui: &mut Ui, lead: &str) {
    let theme = Theme::of(ui.ctx());
    let rect = controls::paragraph(
        ui,
        lead,
        controls::HINT,
        theme.c.muted,
        ui.available_width(),
    );
    let response = ui.interact(rect, ui.scope_id().with(lead), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, lead);
    ui.add_space(GAP);
}

/// A dialog's actions, its submit waiting out a rate limit.
pub(super) fn actions(
    ui: &mut Ui,
    label: &str,
    pending: Option<&str>,
    errors: &FormErrors,
) -> (bool, bool) {
    match errors.cooldown() {
        0 => dialog_actions(ui, Button::new(label).pending(pending)),
        seconds => {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            dialog_actions(ui, Button::new(&submit_cooldown(seconds)).disabled(true))
        }
    }
}

// ------------------------------------------------------- step 1: confirm

#[derive(Default)]
struct ConfirmStep {
    current: String,
    errors: FormErrors,
    request: Request<TotpSetup>,
    /// The API wants a fresh sign-in first: "Mit … bestätigen".
    reauth: bool,
    confirm: Option<Flow>,
}

fn confirm_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut ConfirmStep,
    has_password: bool,
    provider: Option<&AuthProvider>,
) -> Next {
    if let Some(result) = poll(&mut s.request) {
        match result {
            Ok(setup) => return Next::Go(Box::new(Dialog::Scan(ScanStep::new(setup)))),
            Err(e) => {
                let failure = Failure::from_api(&e);
                s.errors = FormErrors::default();
                if failure.code == "reauth_required" {
                    s.reauth = true;
                } else {
                    s.errors.from_failure(&failure, &["current_password"]);
                }
            }
        }
    }
    if let Some(result) = poll_flow(&mut s.confirm) {
        match result {
            Ok(done) => {
                if signed_in_afresh(app, done) {
                    s.reauth = false;
                    s.errors = FormErrors::default();
                }
            }
            Err(error) => oidc::fail(&mut s.errors, &error, &["current_password"]),
        }
    }
    let ctx = ui.ctx().clone();
    let pending = s.request.is_some();
    let confirm_label = s.confirm.as_ref().map(Flow::label);
    let mut confirm = false;
    let output = Modal::new("two-factor", texts::security_two_factor_set_up_title())
        .dirty(!s.current.is_empty())
        .show(
            &ctx,
            |ui| {
                lead(ui, texts::security_two_factor_set_up_lead());
                let mut submitted = false;
                if has_password {
                    let current = TextField::new("authenticator_current_password", &mut s.current)
                        .label(texts::security_current_password())
                        .password()
                        .autofocus(true)
                        .error(s.errors.field("current_password"))
                        .show(ui);
                    if current.response.changed() {
                        s.errors.clear_field("current_password");
                    }
                    submitted = current.submitted;
                    ui.add_space(GAP);
                }
                if s.reauth {
                    confirm = reauth_note(ui, provider, confirm_label.as_deref());
                    ui.add_space(GAP);
                }
                dialog_error(ui, &s.errors);
                let (cancel, clicked) = actions(
                    ui,
                    texts::security_two_factor_set_up_next(),
                    pending.then_some(texts::security_two_factor_set_up_loading()),
                    &s.errors,
                );
                (cancel, clicked || submitted)
            },
            None,
        );
    let (cancel, submit) = output.inner;
    if cancel || output.close_requested {
        return Next::Close;
    }
    if confirm && s.confirm.is_none() && provider.is_some() {
        s.errors = FormErrors::default();
        s.confirm = confirm_flow(&ctx, app, provider);
    }
    if submit && !pending && s.errors.cooldown() == 0 {
        if has_password && s.current.is_empty() {
            s.errors.set_fields(vec![(
                "current_password",
                field_message("current_password", "required"),
            )]);
        } else {
            s.errors = FormErrors::default();
            let http = app.client.http().clone();
            let password = has_password.then(|| s.current.clone());
            s.request = Some(Pending::spawn(app.client, async move {
                http.totp_setup(password.as_deref()).await
            }));
        }
    }
    s.errors.focus = None;
    Next::Stay
}

// ------------------------------------------------------------- code form

/// A dialog's form with the code as its one field (`CodeForm`).
struct CodeForm<T> {
    code: String,
    errors: FormErrors,
    request: Request<T>,
}

impl<T> Default for CodeForm<T> {
    fn default() -> Self {
        Self {
            code: String::new(),
            errors: FormErrors::default(),
            request: None,
        }
    }
}

impl<T: Send + 'static> CodeForm<T> {
    /// The answer of a code that was right; a refusal goes to the form.
    fn answer(&mut self) -> Option<T> {
        match poll(&mut self.request)? {
            Ok(answer) => Some(answer),
            Err(e) => {
                self.errors.from_failure(&Failure::from_api(&e), &["code"]);
                None
            }
        }
    }

    /// The field, the error and the actions: (Abbrechen, submit).
    fn show(
        &mut self,
        ui: &mut Ui,
        (label, hint): (&str, Option<&str>),
        submit: &str,
        submitting: &str,
    ) -> (bool, bool) {
        let submitted = code_field(
            ui,
            "authenticator_code",
            label,
            hint,
            true,
            &mut self.code,
            &mut self.errors,
        );
        dialog_error(ui, &self.errors);
        let pending = self.request.is_some().then_some(submitting);
        let (cancel, clicked) = actions(ui, submit, pending, &self.errors);
        (cancel, clicked || submitted)
    }

    /// Sends the code with `send`, unless it is missing or on its way.
    fn submit<F>(&mut self, app: &AppCtx, send: impl FnOnce(gelabber_client::Http, String) -> F)
    where
        F: Future<Output = Result<T, ApiError>> + Send + 'static,
    {
        if self.request.is_some() || self.errors.cooldown() > 0 {
            return;
        }
        let code = self.code.trim();
        if code.is_empty() {
            self.errors
                .set_fields(vec![("code", field_message("code", "required"))]);
        } else {
            self.errors = FormErrors::default();
            let request = send(app.client.http().clone(), code.to_owned());
            self.request = Some(Pending::spawn(app.client, request));
        }
        self.errors.focus = None;
    }
}

// ---------------------------------------------------------- step 2: scan

struct ScanStep {
    setup: TotpSetup,
    /// `None` only for an address too long for a QR code; the key as text
    /// is there either way.
    qr: Option<QrCode>,
    form: CodeForm<RecoveryCodes>,
}

impl ScanStep {
    fn new(setup: TotpSetup) -> Self {
        Self {
            qr: QrCode::encode_text(&setup.uri, QrCodeEcc::Medium).ok(),
            setup,
            form: CodeForm::default(),
        }
    }
}

/// The key in groups of four, easier to type into the app.
fn groups(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    let groups: Vec<String> = chars.chunks(4).map(|c| c.iter().collect()).collect();
    groups.join(" ")
}

fn scan_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut ScanStep,
    change: &mut Option<Change>,
) -> Next {
    if let Some(created) = s.form.answer() {
        *change = Some(Change::Stale);
        return Next::Go(Box::new(Dialog::Codes(CodesStep::new(created))));
    }
    let ctx = ui.ctx().clone();
    let output = Modal::new("two-factor", texts::security_two_factor_set_up_title())
        .dirty(true)
        .show(
            &ctx,
            |ui| {
                lead(ui, texts::security_two_factor_set_up_scan());
                if let Some(qr) = &s.qr {
                    qr_code(ui, qr, texts::security_two_factor_set_up_qr());
                    ui.add_space(GAP);
                }
                key(ui, &s.setup.secret);
                ui.add_space(GAP);
                s.form.show(
                    ui,
                    (texts::security_two_factor_set_up_code(), None),
                    texts::security_two_factor_set_up_submit(),
                    texts::security_two_factor_set_up_submitting(),
                )
            },
            None,
        );
    let (cancel, submit) = output.inner;
    if cancel || output.close_requested {
        return Next::Close;
    }
    if submit {
        s.form.submit(
            app,
            |http, code| async move { http.totp_confirm(&code).await },
        );
    }
    Next::Stay
}

/// `.qr-code`: 200px, centred.
const QR_SIDE: f32 = 200.0;
/// The white margin a scanner needs around the code, in modules.
const QUIET_ZONE: i32 = 4;

/// `qr` in black on white, as scanners expect, also in a dark theme.
fn qr_code(ui: &mut Ui, qr: &QrCode, label: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), QR_SIDE), Sense::hover());
    let side = crate::widgets::snap(
        ui.ctx(),
        Rect::from_center_size(row.center(), vec2(QR_SIDE, QR_SIDE)),
    );
    let response = ui.interact(side, ui.scope_id().with("qr-code"), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Image, label);
    let theme = Theme::of(ui.ctx());
    ui.painter()
        .rect_filled(side, corner(theme.radius.md), Color32::WHITE);
    // Whole device pixels per module, so the edges stay sharp.
    let ppp = ui.ctx().pixels_per_point();
    let modules = qr.size() + 2 * QUIET_ZONE;
    let module = ((QR_SIDE * ppp / modules as f32).floor() / ppp).max(1.0 / ppp);
    let margin = ((QR_SIDE - module * qr.size() as f32) / 2.0 * ppp).round() / ppp;
    let mut mesh = egui::Mesh::default();
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) {
                let at = side.min + vec2(margin + x as f32 * module, margin + y as f32 * module);
                mesh.add_colored_rect(
                    Rect::from_min_size(at, vec2(module, module)),
                    Color32::BLACK,
                );
            }
        }
    }
    ui.painter().add(mesh);
}

/// `.two-factor-key`: the key for typing, and its copy button.
fn key(ui: &mut Ui, secret: &str) {
    let theme = Theme::of(ui.ctx());
    controls::paragraph(
        ui,
        texts::security_two_factor_set_up_secret(),
        controls::HINT,
        theme.c.muted,
        ui.available_width(),
    );
    ui.add_space(4.0);
    mono(ui, &groups(secret), ui.available_width());
    ui.add_space(8.0);
    copy_button(
        ui,
        texts::security_two_factor_set_up_copy_secret(),
        secret,
        ButtonVariant::Secondary,
    );
}

/// A code in the fixed-width font, wrapped to `width`.
fn mono(ui: &mut Ui, shown: &str, width: f32) {
    let theme = Theme::of(ui.ctx());
    let galley = ui.painter().layout(
        shown.to_owned(),
        egui::FontId::monospace(text::BODY.size),
        theme.c.text,
        width,
    );
    let (rect, response) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, shown);
    ui.painter().galley(rect.min, galley, theme.c.text);
}

// ---------------------------------------------------------- step 3: codes

struct CodesStep {
    codes: Vec<String>,
    /// They are in a file or on the clipboard; closing asks no more.
    saved: Arc<AtomicBool>,
}

impl CodesStep {
    fn new(created: RecoveryCodes) -> Self {
        Self {
            codes: created.recovery_codes,
            saved: Arc::default(),
        }
    }
}

/// `RecoveryCodes`: the codes, shown only now, to save or copy.
fn codes_dialog(ui: &mut Ui, app: &mut AppCtx, s: &mut CodesStep) -> Next {
    let ctx = ui.ctx().clone();
    let output = Modal::new("two-factor", texts::security_two_factor_codes_title())
        .dirty(!s.saved.load(Ordering::Acquire))
        .show(
            &ctx,
            |ui| {
                lead(ui, texts::security_two_factor_codes_lead());
                codes_list(ui, &s.codes);
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let download = Button::new(texts::security_two_factor_codes_download()).small();
                    if ui.add(download).clicked() {
                        download_codes(ui.ctx(), app, s);
                    }
                    if copy_button(
                        ui,
                        texts::security_two_factor_codes_copy(),
                        &s.codes.join("\n"),
                        ButtonVariant::Secondary,
                    ) {
                        s.saved.store(true, Ordering::Release);
                    }
                });
                ui.add_space(GAP);
                let mut done = false;
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        done = ui
                            .add(Button::new(texts::security_two_factor_codes_done()).primary())
                            .clicked();
                    },
                );
                done
            },
            None,
        );
    if output.inner || output.close_requested {
        return Next::Close;
    }
    Next::Stay
}

/// `.recovery-codes`: two columns on the surface.
fn codes_list(ui: &mut Ui, codes: &[String]) {
    let theme = Theme::of(ui.ctx());
    egui::Frame::new()
        .fill(theme.c.surface)
        .corner_radius(corner(theme.radius.md))
        .inner_margin(12.0)
        .show(ui, |ui| {
            let width = ui.available_width();
            let column = (width - 16.0) / 2.0;
            let top = ui.cursor().min;
            let mut line = 0.0f32;
            for (i, code) in codes.iter().enumerate() {
                let (row, col) = (i / 2, i % 2);
                let at = pos2(
                    top.x + col as f32 * (column + 16.0),
                    top.y + row as f32 * (line + 6.0),
                );
                let cell = Rect::from_min_size(at, vec2(column, 24.0));
                controls::place(ui, egui::UiBuilder::new().max_rect(cell), |ui| {
                    mono(ui, code, column);
                    line = line.max(ui.min_rect().height());
                });
            }
            let rows = codes.len().div_ceil(2) as f32;
            let height = (rows * (line + 6.0) - 6.0).max(0.0);
            ui.allocate_exact_size(vec2(width, height), Sense::hover());
        });
}

fn download_codes(ctx: &egui::Context, app: &AppCtx, s: &CodesStep) {
    let email = app
        .client
        .with_state(|st| st.me().map(|m| m.email.clone()))
        .unwrap_or_default();
    let text = format!(
        "{}\n\n{}\n",
        texts::security_two_factor_codes_file_title(&email),
        s.codes.join("\n")
    );
    let name = format!("{}.txt", texts::security_two_factor_codes_file_name());
    let saved = s.saved.clone();
    crate::platform::files::save_then(
        ctx,
        texts::security_two_factor_codes_title(),
        &name,
        text.into_bytes(),
        move || saved.store(true, Ordering::Release),
    );
}

// -------------------------------------------------- new codes, turn off

/// "Neue Codes": a code, then the ten new recovery codes.
fn new_codes_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    form: &mut CodeForm<RecoveryCodes>,
    change: &mut Option<Change>,
) -> Next {
    if let Some(created) = form.answer() {
        *change = Some(Change::Stale);
        return Next::Go(Box::new(Dialog::Codes(CodesStep::new(created))));
    }
    let (cancel, submit) = code_dialog(
        ui,
        form,
        texts::security_two_factor_new_codes_title(),
        texts::security_two_factor_new_codes_lead(),
        texts::security_two_factor_new_codes_submit(),
        texts::security_two_factor_new_codes_submitting(),
    );
    if cancel {
        return Next::Close;
    }
    if submit {
        form.submit(app, |http, code| async move {
            http.new_recovery_codes(&code).await
        });
    }
    Next::Stay
}

/// "Abschalten", with a code.
fn turn_off_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    form: &mut CodeForm<SignInMethods>,
    change: &mut Option<Change>,
) -> Next {
    if let Some(methods) = form.answer() {
        *change = Some(Change::Methods(methods));
        return Next::Close;
    }
    let (cancel, submit) = code_dialog(
        ui,
        form,
        texts::security_two_factor_turn_off_title(),
        texts::security_two_factor_turn_off_lead(),
        texts::security_two_factor_turn_off(),
        texts::security_two_factor_turn_off_submitting(),
    );
    if cancel {
        return Next::Close;
    }
    if submit {
        form.submit(
            app,
            |http, code| async move { http.totp_disable(&code).await },
        );
    }
    Next::Stay
}

/// The dialog of a [`CodeForm`] under a `lead`: (closed, submit).
fn code_dialog<T: Send + 'static>(
    ui: &mut Ui,
    form: &mut CodeForm<T>,
    title: &str,
    about: &str,
    submit: &str,
    submitting: &str,
) -> (bool, bool) {
    let ctx = ui.ctx().clone();
    let output = Modal::new("two-factor", title).show(
        &ctx,
        |ui| {
            lead(ui, about);
            form.show(
                ui,
                (
                    texts::security_two_factor_code(),
                    Some(texts::security_two_factor_code_hint()),
                ),
                submit,
                submitting,
            )
        },
        None,
    );
    let (cancel, submit) = output.inner;
    (cancel || output.close_requested, submit)
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use super::*;
    use crate::app::testkit::{
        FakeApi, Reply, click, click_role, launcher, wait_for_label, wait_for_text, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{input, type_into, wait_for_painted};

    /// What the app sent: `METHOD path` and the body.
    type Sent = Arc<Mutex<Vec<(String, Value)>>>;
    type App = egui_kittest::Harness<'static, crate::Launcher>;

    /// The account as the stand-in keeps it.
    #[derive(Clone)]
    struct Account {
        available: bool,
        on: bool,
        left: u32,
    }

    fn methods(account: &Account) -> Reply {
        Reply::json(json!({
            "password": true, "providers": [],
            "two_factor": {
                "available": account.available,
                "since": account.on.then_some("2026-12-17T10:00:00Z"),
                "recovery_codes_left": account.left
            }
        }))
    }

    fn refused(fields: Value) -> Reply {
        Reply::status(
            422,
            json!({"error": "validation_failed", "message": "x", "fields": fields}),
        )
    }

    fn codes(from: usize) -> Vec<String> {
        (from..from + 10)
            .map(|n| format!("K7QX-M2PD-9HTR-{n:04}"))
            .collect()
    }

    /// The server's two-factor routes: the password is `parity-pass-123`,
    /// every code is `123456`. The bodies the app sent are in the list.
    fn server(account: Account) -> (FakeApi, Sent) {
        let account = Mutex::new(account);
        let bodies: Sent = Arc::default();
        let seen = bodies.clone();
        let api = FakeApi::start(true, move |method, at, body| {
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            let mut account = account.lock();
            let right = body["code"] == "123456";
            let reply = match (method, at) {
                ("GET", "/auth/methods") => return Some(methods(&account)),
                // Owning no server, she may delete the account.
                ("GET", "/servers") => return Some(Reply::json(json!([]))),
                ("POST", "/auth/totp/setup") if body["current_password"] != "parity-pass-123" => {
                    refused(json!({"current_password": "wrong"}))
                }
                ("POST", "/auth/totp/setup") => Reply::json(json!({
                    "secret": "JBSWY3DPEHPK3PXP",
                    "uri": "otpauth://totp/Gelabber:lena%40example.test?secret=JBSWY3DPEHPK3PXP&issuer=Gelabber"
                })),
                (_, "/auth/totp/confirm" | "/auth/totp" | "/auth/recovery-codes") if !right => {
                    refused(json!({"code": "wrong"}))
                }
                ("POST", "/auth/totp/confirm") => {
                    (account.on, account.left) = (true, 10);
                    Reply::json(json!({"recovery_codes": codes(0)}))
                }
                ("POST", "/auth/recovery-codes") => {
                    account.left = 10;
                    Reply::json(json!({"recovery_codes": codes(10)}))
                }
                ("DELETE", "/auth/totp") => {
                    (account.on, account.left) = (false, 0);
                    methods(&account)
                }
                // Turned on elsewhere: asks although the methods said no.
                ("POST", "/auth/password") if body["code"].is_null() => {
                    refused(json!({"code": "required"}))
                }
                ("POST", "/auth/password") => Reply::json(
                    json!({"user": crate::app::testkit::lena(), "csrf_token": "c", "operator": false}),
                ),
                ("DELETE", "/me") => refused(json!({"code": "used"})),
                _ => return workspace(method, at),
            };
            seen.lock().push((format!("{method} {at}"), body));
            Some(reply)
        });
        (api, bodies)
    }

    fn security(api: &FakeApi) -> App {
        let mut h = launcher(api, super::super::sign_in::SECURITY_PATH);
        wait_for_label(&mut h, "Zum Anmelden mit deiner E-Mail-Adresse.");
        h
    }

    /// The dialog's button: its row behind it has one of the same name.
    fn click_last_button(h: &mut App, label: &str) {
        crate::app::testkit::click_last(h, Role::Button, label);
    }

    fn type_over(h: &mut App, label: &str, text: &str) {
        input(h, label).focus();
        h.step();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.step();
        type_into(h, label, text);
    }

    const ON: Account = Account {
        available: true,
        on: true,
        left: 3,
    };
    const OFF: Account = Account {
        available: true,
        on: false,
        left: 0,
    };

    /// Set up: the password, the QR code with its key, a first code, then
    /// the ten recovery codes, which closing does not lose by accident.
    #[test]
    fn setting_up_ends_on_the_recovery_codes() {
        let _config = TempConfig::new("two-factor-set-up");
        let (api, _) = server(OFF);
        let mut h = security(&api);
        click_role(&mut h, Role::Button, "Einrichten");
        wait_for_label(&mut h, "Aktuelles Passwort");
        type_into(&mut h, "Aktuelles Passwort", "nope");
        click(&mut h, "Weiter");
        wait_for_painted(&mut h, "Das Passwort stimmt nicht.");
        assert!(h.query_by_label("JBSW Y3DP EHPK 3PXP").is_none());

        type_over(&mut h, "Aktuelles Passwort", "parity-pass-123");
        click(&mut h, "Weiter");
        wait_for_label(&mut h, "JBSW Y3DP EHPK 3PXP");
        h.get_by_role_and_label(Role::Image, "QR-Code für die Authenticator-App");
        type_into(&mut h, "Code aus der App", "123456");
        click_last_button(&mut h, "Einrichten");

        wait_for_label(&mut h, "Wiederherstellungscodes");
        for code in codes(0) {
            h.get_by_label(&code);
        }
        // Not saved yet: closing asks first.
        h.key_press(egui::Key::Escape);
        wait_for_label(&mut h, "Änderungen verwerfen?");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        crate::screens::chat::clipboard::set_copier(&h.ctx, |ctx, text| {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("copied"), text.to_owned()));
            true
        });
        click(&mut h, "Kopieren");
        wait_for_label(&mut h, "Kopiert");
        let copied: String = h
            .ctx
            .data(|d| d.get_temp(egui::Id::unique("copied")))
            .expect("copied");
        assert_eq!(copied, codes(0).join("\n"));
        click(&mut h, "Fertig");
        wait_for_text(&mut h, "Noch 10 Wiederherstellungscodes.");
        assert!(h.query_by_label("Änderungen verwerfen?").is_none());
    }

    /// The saved file names the account and holds every code.
    #[test]
    fn the_recovery_codes_go_into_a_file() {
        use crate::platform::files::{Choosers, set_choosers};
        let _config = TempConfig::new("two-factor-file");
        let (api, _) = server(ON);
        let mut h = security(&api);
        let dir = std::env::temp_dir().join(format!("gelabber-codes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        set_choosers(
            &h.ctx,
            Choosers {
                bus: None,
                portal: false,
                native: false,
                osascript: String::new(),
                zenity: String::new(),
                kdialog: String::new(),
                downloads: Some(dir.clone()),
            },
        );
        click(&mut h, "Neue Codes");
        wait_for_label(&mut h, "Code aus der Authenticator-App");
        type_into(&mut h, "Code aus der Authenticator-App", "123456");
        click(&mut h, "Codes erstellen");
        wait_for_label(&mut h, &codes(10)[0]);
        click(&mut h, "Herunterladen");
        wait_for_text(&mut h, "Gespeichert unter");
        let file = dir.join("gelabber-wiederherstellungscodes.txt");
        assert_eq!(
            std::fs::read_to_string(&file).expect("file"),
            format!(
                "Gelabber: Wiederherstellungscodes für lena@example.test\n\n{}\n",
                codes(10).join("\n")
            )
        );
        let _ = std::fs::remove_dir_all(&dir);
        // In a file now: closing does not ask.
        click(&mut h, "Fertig");
        wait_for_text(&mut h, "Noch 10 Wiederherstellungscodes.");
    }

    /// Turning it off takes a code too.
    #[test]
    fn turning_it_off_takes_a_code() {
        let _config = TempConfig::new("two-factor-off");
        let (api, _) = server(ON);
        let mut h = security(&api);
        wait_for_text(&mut h, "Noch 3 Wiederherstellungscodes.");
        click_role(&mut h, Role::Button, "Abschalten");
        wait_for_label(&mut h, "Code aus der Authenticator-App");
        type_into(&mut h, "Code aus der Authenticator-App", "000000");
        click_last_button(&mut h, "Abschalten");
        wait_for_painted(&mut h, "Der Code stimmt nicht.");
        type_over(&mut h, "Code aus der Authenticator-App", "123456");
        click_last_button(&mut h, "Abschalten");
        wait_for_text(&mut h, "Abgeschaltet.");
        wait_for_label(&mut h, "Einrichten");
    }

    /// A server without a key for it, or from before v0.22, offers nothing.
    #[test]
    fn the_row_shows_only_where_it_can_be_set_up() {
        let _config = TempConfig::new("two-factor-none");
        let (api, _) = server(Account {
            available: false,
            ..OFF
        });
        let h = security(&api);
        assert!(h.query_by_label("Authenticator-App").is_none());
        let api = FakeApi::start(true, |method, at, _| match (method, at) {
            ("GET", "/auth/methods") => {
                Some(Reply::json(json!({"password": true, "providers": []})))
            }
            _ => workspace(method, at),
        });
        let h = security(&api);
        assert!(h.query_by_label("Authenticator-App").is_none());
        // Without the key an account that has it can still turn it off.
        let (api, _) = server(Account {
            available: false,
            ..ON
        });
        let mut h = security(&api);
        wait_for_label(&mut h, "Abschalten");
    }

    /// A new password and deleting the account send the code; a server that
    /// asks although the page knew of none gets the field.
    #[test]
    fn the_changes_that_need_a_code_ask_for_it() {
        let _config = TempConfig::new("two-factor-step-up");
        let (api, bodies) = server(OFF);
        let mut h = security(&api);
        click_role(&mut h, Role::Button, "Ändern");
        wait_for_label(&mut h, "Neues Passwort");
        assert!(h.query_by_label("Code aus der Authenticator-App").is_none());
        type_into(&mut h, "Aktuelles Passwort", "parity-pass-123");
        type_into(&mut h, "Neues Passwort", "parity-pass-456");
        click_last_button(&mut h, "Passwort ändern");
        wait_for_label(&mut h, "Code aus der Authenticator-App");
        type_into(&mut h, "Code aus der Authenticator-App", "123456");
        click_last_button(&mut h, "Passwort ändern");
        wait_for_text(&mut h, "Geändert. Andere Geräte sind abgemeldet.");
        assert_eq!(bodies.lock()[1].1["code"], "123456");

        let (api, bodies) = server(ON);
        let mut h = security(&api);
        wait_for_text(&mut h, "Noch 3 Wiederherstellungscodes.");
        // The account's data are at the area's end.
        h.set_size(vec2(1280.0, 1200.0));
        click_role(&mut h, Role::Button, "Konto löschen");
        wait_for_label(&mut h, "Code aus der Authenticator-App");
        type_into(&mut h, "Passwort", "parity-pass-123");
        click_last_button(&mut h, "Konto löschen");
        wait_for_painted(&mut h, "Code: Angabe fehlt.");
        assert!(bodies.lock().is_empty(), "nothing was sent without it");
        type_into(&mut h, "Code aus der Authenticator-App", "123456");
        click_last_button(&mut h, "Konto löschen");
        wait_for_painted(
            &mut h,
            "Diesen Code hast du schon benutzt. Warte auf den nächsten.",
        );
        assert_eq!(
            *bodies.lock(),
            vec![(
                "DELETE /me".to_owned(),
                json!({"password": "parity-pass-123", "code": "123456", "keep_messages": false})
            )]
        );
    }
}
