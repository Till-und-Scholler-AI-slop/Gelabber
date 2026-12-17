//! The report dialog ("Server melden" of components/DirectoryDialogs.tsx,
//! generalised in GEL-131): a reason and details that go to the instance's
//! operator, about a server, a message or a person, or (GEL-136) a message
//! flagged to the server's moderators. A server's report and a flag close
//! with a toast; a report of a message or a person thanks and offers to
//! block them.

use egui::{Sense, Ui, vec2};
use gelabber_client::{ApiError, OpState, ReportBody, ReportFiled, ReportReason};
use gelabber_i18n::{common, discovery as texts};
use uuid::Uuid;

use super::confirm::Question;
use super::notify::radio_card;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, ButtonVariant, FormError, Modal};

/// `REPORT_DETAILS_MAX` (operator's `reports::DETAILS_MAX`).
const DETAILS_MAX: usize = 1000;

/// `REPORT_REASONS`, in the order the dialog lists them.
const REASONS: [ReportReason; 5] = [
    ReportReason::Spam,
    ReportReason::Harassment,
    ReportReason::Sexual,
    ReportReason::Illegal,
    ReportReason::Other,
];

pub(crate) fn reason_label(reason: ReportReason) -> &'static str {
    match reason {
        ReportReason::Spam => texts::report_reasons_spam(),
        ReportReason::Harassment => texts::report_reasons_harassment(),
        ReportReason::Sexual => texts::report_reasons_sexual(),
        ReportReason::Illegal => texts::report_reasons_illegal(),
        ReportReason::Other => texts::report_reasons_other(),
    }
}

/// `validateReportDetails`: required for "Sonstiges"; line breaks and
/// tabs are allowed.
pub fn validate_details(raw: &str, reason: ReportReason) -> Option<&'static str> {
    let value = raw.trim();
    if value.chars().count() > DETAILS_MAX {
        Some("too_long")
    } else if value
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        Some("invalid")
    } else if value.is_empty() && reason == ReportReason::Other {
        Some("required")
    } else {
        None
    }
}

/// Whether a server of `version` takes reports of messages and people
/// (v0.20). A v0.19 server, or one that has not named its version yet,
/// answers those routes with `404`, so their entries stay hidden. Serves
/// v0.19 servers; remove in v0.21.
pub fn reports_people(version: Option<&str>) -> bool {
    version.is_some_and(|v| gelabber_client::version::at_least(v, 0, 20))
}

/// What is reported, with the name the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A directory listing.
    Server { id: Uuid, name: String },
    /// A message of someone else; `name` is its author's.
    Message {
        id: Uuid,
        author: Uuid,
        name: String,
    },
    /// A person other than the reporter.
    Account { id: Uuid, name: String },
    /// A message of someone else in a server channel, to that server's
    /// moderators; `name` is its author's, `excerpt` its text in one line.
    Flag {
        id: Uuid,
        name: String,
        excerpt: String,
    },
}

impl Target {
    fn id(&self) -> Uuid {
        match self {
            Self::Server { id, .. }
            | Self::Message { id, .. }
            | Self::Account { id, .. }
            | Self::Flag { id, .. } => *id,
        }
    }

    fn title(&self) -> String {
        match self {
            Self::Server { .. } => texts::report_title().to_owned(),
            Self::Message { .. } => texts::report_title_message().to_owned(),
            Self::Account { name, .. } => texts::report_title_account(name),
            Self::Flag { .. } => texts::flag_title().to_owned(),
        }
    }

    fn lead(&self) -> String {
        match self {
            Self::Server { name, .. } => texts::report_lead(name),
            Self::Message { name, .. } => texts::report_lead_message(name),
            Self::Account { name, .. } => texts::report_lead_account(name),
            Self::Flag { .. } => texts::flag_lead().to_owned(),
        }
    }

    /// The message the form shows under the lead: author and excerpt.
    fn quote(&self) -> Option<(&str, &str)> {
        match self {
            Self::Flag { name, excerpt, .. } => Some((name, excerpt)),
            _ => None,
        }
    }

    /// The toast a filed report closes with; `None`: the thanks instead.
    fn sent(&self) -> Option<&'static str> {
        match self {
            Self::Server { .. } => Some(texts::report_sent()),
            Self::Flag { .. } => Some(texts::flag_sent()),
            Self::Message { .. } | Self::Account { .. } => None,
        }
    }

    /// The person the thanks offer to block.
    fn person(&self) -> Option<(Uuid, &str)> {
        match self {
            Self::Server { .. } | Self::Flag { .. } => None,
            Self::Message { author, name, .. } => Some((*author, name)),
            Self::Account { id, name } => Some((*id, name)),
        }
    }
}

pub struct ReportDialog {
    target: Target,
    /// No reason is chosen for the reporter.
    reason: Option<ReportReason>,
    details: String,
    errors: FormErrors,
    pending: Option<Pending<Result<ReportFiled, ApiError>>>,
    /// The operator has it: the thanks instead of the form.
    filed: bool,
}

impl ReportDialog {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            reason: None,
            details: String::new(),
            errors: FormErrors::default(),
            pending: None,
            filed: false,
        }
    }
}

/// The dialog's lead: 14px muted (`.discover-request-lead`).
pub(crate) fn lead(ui: &mut Ui, s: &str) {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let block = Block::wrapped(ui, s, text::BODY, theme.c.muted, width);
    let (rect, response) = ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
    block.paint(ui.painter(), rect.min);
    crate::widgets::announce(&response, egui::Role::Label, s);
}

/// The form's end: "Abbrechen" and the submit button, right-aligned; after
/// a 429 the button waits out `cooldown` seconds, saying so
/// (`SubmitButton`'s `cooldown`). Returns (cancel, submit).
pub(crate) fn buttons(
    ui: &mut Ui,
    submit: &str,
    sending: &str,
    pending: bool,
    cooldown: u64,
) -> (bool, bool) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 36.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = space::S2;
            let sent = if cooldown > 0 {
                // Each second drops one, as useCooldown's timer does.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
                let waiting = gelabber_i18n::app::submit_cooldown(cooldown);
                ui.add(Button::new(&waiting).primary().disabled(true));
                false
            } else {
                ui.add(
                    Button::new(submit)
                        .primary()
                        .pending(pending.then_some(sending)),
                )
                .clicked()
            };
            let cancel = ui.add(Button::new(common::cancel()).ghost()).clicked();
            (cancel, sent)
        },
    )
    .inner
}

pub(crate) fn form_error(ui: &mut Ui, errors: &FormErrors) {
    if let Some(message) = &errors.form {
        let theme = Theme::of(ui.ctx());
        ui.add(
            FormError::new(message)
                .on(theme.c.elevated)
                .reference(errors.reference.as_deref()),
        );
    }
}

/// The dialog; false once it closes.
pub fn show(ui: &mut Ui, app: &mut AppCtx, d: &mut ReportDialog) -> bool {
    if let Some(result) = poll(&mut d.pending) {
        match result {
            Ok(_) if let Some(toast) = d.target.sent() => {
                app.toasts.notify(toast);
                return false;
            }
            Ok(_) => d.filed = true,
            Err(error) => d
                .errors
                .from_failure(&Failure::from_api(&error), &["reason", "details"]),
        }
    }
    let ctx = ui.ctx().clone();
    let mut done = false;
    let output = Modal::new(("report", d.target.id()), &d.target.title()).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = space::S5;
            done = if d.filed {
                thanks(ui, app, &d.target)
            } else {
                form(ui, app, d)
            };
        },
        None,
    );
    !(output.close_requested || done)
}

/// After the report: the thanks, "{name} blockieren" unless they are
/// blocked already, and "Schließen". True once closed.
fn thanks(ui: &mut Ui, app: &mut AppCtx, target: &Target) -> bool {
    lead(ui, texts::report_thanks());
    let person = target.person();
    let (known, blocked, busy) = person.map_or((false, false, false), |(user, _)| {
        app.client.with_state(|s| {
            (
                s.blocks.is_some(),
                s.blocks_user(user),
                matches!(s.op(&format!("block:{user}")), Some(OpState::Pending)),
            )
        })
    });
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 36.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = space::S2;
            let close = ui.add(Button::new(common::close()).primary()).clicked();
            if let Some((user, name)) = person
                && known
                && !blocked
            {
                let label = texts::report_block(name);
                let block = Button::new(&label)
                    .variant(ButtonVariant::DangerOutline)
                    .disabled(busy);
                if ui.add(block).clicked() {
                    super::ask(ui.ctx(), Question::block(user, name));
                }
            }
            close
        },
    )
    .inner
}

/// The reasons, the details and the buttons. True once cancelled.
fn form(ui: &mut Ui, app: &AppCtx, d: &mut ReportDialog) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let pending = d.pending.is_some();
    lead(ui, &d.target.lead());
    if let Some((name, excerpt)) = d.target.quote() {
        quote(ui, name, excerpt);
    }
    // The reasons: the legend, 8px, the cards 8px apart.
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S2;
        let width = ui.available_width();
        let legend = Block::single(ui, texts::report_reason(), text::UI, c.text);
        let (rect, response) = ui.allocate_exact_size(vec2(width, legend.height()), Sense::hover());
        legend.paint(ui.painter(), rect.min);
        crate::widgets::announce(&response, egui::Role::Label, texts::report_reason());
        for reason in REASONS {
            let checked = d.reason == Some(reason);
            if radio_card(ui, reason_label(reason), None, checked, false) {
                d.reason = Some(reason);
                d.errors.clear_field("details");
                d.errors.clear_field("reason");
            }
        }
        if let Some(error) = d.errors.field("reason") {
            let block = Block::wrapped(ui, error, text::META, c.danger, width);
            let (rect, response) =
                ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
            block.paint(ui.painter(), rect.min);
            crate::widgets::announce(&response, egui::Role::Alert, error);
        }
    });
    // "Details": the label, the textarea (rows 3), the hint or error.
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S1_5;
        let width = ui.available_width();
        let label = Block::single(ui, texts::report_details(), text::UI, c.text);
        let (rect, _) = ui.allocate_exact_size(vec2(width, label.height()), Sense::hover());
        label.paint(ui.painter(), rect.min);
        let error = d.errors.field("details").map(str::to_owned);
        let response = crate::screens::settings::controls::textarea(
            ui,
            "report-details",
            texts::report_details(),
            &mut d.details,
            88.0,
            error.is_some(),
        );
        if response.changed() {
            if d.details.chars().count() > DETAILS_MAX {
                d.details = d.details.chars().take(DETAILS_MAX).collect();
            }
            d.errors.clear_field("details");
        }
        let (note, color) = match &error {
            Some(error) => (error.as_str(), c.danger),
            None => (texts::report_details_hint(), c.muted),
        };
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(note));
        let block = Block::wrapped(ui, note, text::META, color, width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
        block.paint(ui.painter(), rect.min);
    });
    form_error(ui, &d.errors);
    let cooldown = d.errors.cooldown();
    let (cancel, sent) = buttons(
        ui,
        texts::report_submit(),
        texts::report_sending(),
        pending,
        cooldown,
    );
    if sent && !pending {
        submit(app, d);
    }
    cancel
}

/// The flagged message: its author over its text, in a box with a bar on
/// the left, as a reply's quote.
fn quote(ui: &mut Ui, name: &str, excerpt: &str) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let inner = (width - 3.0 - 2.0 * space::S3).max(0.0);
    let author = Block::single(ui, name, text::UI.weight(600.0), c.text);
    let body = Block::wrapped(ui, excerpt, text::BODY, c.muted, inner);
    let height = space::S2 + author.height() + 2.0 + body.height() + space::S2;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, crate::theme::corner(theme.radius.sm), c.surface);
    painter.rect_filled(
        egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
        0.0,
        c.border,
    );
    let x = rect.left() + 3.0 + space::S3;
    author.paint(painter, egui::pos2(x, rect.top() + space::S2));
    body.paint(
        painter,
        egui::pos2(x, rect.top() + space::S2 + author.height() + 2.0),
    );
    crate::widgets::announce(&response, egui::Role::Label, &format!("{name}: {excerpt}"));
}

fn submit(app: &AppCtx, d: &mut ReportDialog) {
    let Some(reason) = d.reason else {
        d.errors
            .set_fields(vec![("reason", texts::report_reason_required().to_owned())]);
        return;
    };
    if let Some(code) = validate_details(&d.details, reason) {
        let message = if code == "required" {
            texts::report_details_required().to_owned()
        } else {
            field_message("details", code)
        };
        d.errors.set_fields(vec![("details", message)]);
        return;
    }
    let details = d.details.trim();
    let body = ReportBody {
        reason,
        details: (!details.is_empty()).then(|| details.to_owned()),
    };
    let http = app.client.http().clone();
    let target = d.target.clone();
    d.pending = Some(Pending::spawn(app.client, async move {
        match target {
            Target::Server { id, .. } => http.report_listing(id, &body).await,
            Target::Message { id, .. } => http.report_message(id, &body).await,
            Target::Account { id, .. } => http.report_user(id, &body).await,
            Target::Flag { id, .. } => http.flag_message(id, &body).await,
        }
    }));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use super::*;
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, LENA, Reply, click_node, click_role, id_of, launcher, wait_for,
        wait_for_label, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
    const HIS: &str = "00000000-0000-4000-8000-000000000101";
    const MINE: &str = "00000000-0000-4000-8000-000000000102";

    /// Requests with their bodies.
    type Sent = Arc<Mutex<Vec<(String, String)>>>;

    fn message(id: &str, author: &str, name: &str, content: &str, n: u8) -> Value {
        json!({
            "id": id, "channel_id": ALLGEMEIN,
            "author": {"id": author, "name": name, "avatar_url": null},
            "content": content, "created_at": format!("2026-11-05T16:{n:02}:00Z"),
            "edited_at": null, "revision": 0, "created_order": n,
        })
    }

    /// Wohnzimmer with Jonas as a member, a message of his and one of
    /// Lena's in #allgemein, nobody blocked until Lena blocks him; reports
    /// and blocks are logged in `sent`.
    fn api(sent: &Sent) -> FakeApi {
        api_of(sent, "0.20.0")
    }

    /// [`api`] for a server of `version`.
    fn api_of(sent: &Sent, version: &'static str) -> FakeApi {
        let sent = sent.clone();
        let blocked = Arc::new(AtomicBool::new(false));
        FakeApi::start(true, move |method, path, body| {
            let log = || {
                sent.lock()
                    .push((format!("{method} {path}"), body.to_owned()))
            };
            match (method, path) {
                ("GET", "/auth/session") => Some(Reply::json(json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                    "operator": false, "server_version": version
                }))),
                ("GET", p) if p == format!("/servers/{HOME}") => {
                    let mut detail = workspace(method, path)?.body;
                    detail["members"].as_array_mut()?.push(json!({
                        "user_id": JONAS, "name": "Jonas", "avatar_url": null,
                        "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": []
                    }));
                    Some(Reply::json(detail))
                }
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                    Some(Reply::json(json!({
                        "messages": [
                            message(HIS, JONAS, "Jonas", "Kauft billige Uhren!", 1),
                            message(MINE, LENA, "Lena", "Bitte nicht.", 2),
                        ],
                        "has_more": false
                    })))
                }
                ("GET", "/users/me/blocks") => {
                    Some(Reply::json(if blocked.load(Ordering::SeqCst) {
                        json!([{"id": JONAS, "name": "Jonas", "avatar_url": null,
                                "created_at": "2026-11-11T10:00:00Z"}])
                    } else {
                        json!([])
                    }))
                }
                ("PUT", p) if p == format!("/users/me/blocks/{JONAS}") => {
                    log();
                    blocked.store(true, Ordering::SeqCst);
                    Some(Reply::status(204, Value::Null))
                }
                ("POST", p) if p.ends_with("/reports") || p.ends_with("/flags") => {
                    log();
                    Some(Reply::status(
                        201,
                        json!({"id": "00000000-0000-4000-8000-0000000000e1",
                               "created_at": "2026-11-11T10:00:00Z"}),
                    ))
                }
                _ => workspace(method, path),
            }
        })
    }

    fn sent_to(sent: &Sent, line: &str) -> Option<String> {
        sent.lock()
            .iter()
            .find(|(l, _)| l == line)
            .map(|(_, b)| b.clone())
    }

    /// The menu of Lena's own message has no "Nachricht melden"; Jonas's
    /// has, and its report goes to the message's route. The thanks offer
    /// to block Jonas, which asks first and then is gone.
    #[test]
    fn a_message_is_reported_and_its_author_can_be_blocked() {
        let _config = TempConfig::new("report-message");
        let sent: Sent = Arc::default();
        let api = api(&sent);
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Bitte nicht.");
        wait_until_idle(&mut harness);
        harness.get_by_label("Bitte nicht.").click_secondary();
        wait_for_label(&mut harness, "Text kopieren");
        assert!(harness.query_by_label("Nachricht melden").is_none());
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label("Text kopieren").is_none()
        });

        harness
            .get_by_label("Kauft billige Uhren!")
            .click_secondary();
        wait_for_label(&mut harness, "Nachricht melden");
        click_role(&mut harness, Role::MenuItem, "Nachricht melden");
        wait_for_label(
            &mut harness,
            "Meldung zur Nachricht von Jonas. Sie geht an den Betreiber. Er sieht die Nachricht so, wie sie jetzt ist, auch wenn sie später geändert oder gelöscht wird.",
        );
        click_role(&mut harness, Role::RadioButton, "Spam");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Melden");
        let line = format!("POST /messages/{HIS}/reports");
        wait_for(&mut harness, "the report", |_| {
            sent_to(&sent, &line).is_some()
        });
        assert_eq!(
            sent_to(&sent, &line).as_deref(),
            Some(r#"{"reason":"spam"}"#)
        );
        wait_for_label(&mut harness, "Danke, der Betreiber sieht es sich an.");

        click_role(&mut harness, Role::Button, "Jonas blockieren");
        wait_for_label(&mut harness, "Jonas blockieren?");
        click_role(&mut harness, Role::Button, "Blockieren");
        let line = format!("PUT /users/me/blocks/{JONAS}");
        wait_for(&mut harness, "the block", |_| {
            sent_to(&sent, &line).is_some()
        });
        wait_for(&mut harness, "the offer to go", |h| {
            h.query_by_label("Jonas blockieren").is_none()
        });
        // The thanks stay until closed.
        harness.get_by_label("Danke, der Betreiber sieht es sich an.");
    }

    /// A v0.19 server has no routes for these reports: neither Jonas's
    /// message nor his profile offers one.
    #[test]
    fn a_v0_19_server_offers_no_report_of_messages_or_people() {
        let _config = TempConfig::new("report-old-server");
        let sent: Sent = Arc::default();
        let api = api_of(&sent, "0.19.0");
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Kauft billige Uhren!");
        wait_until_idle(&mut harness);
        harness
            .get_by_label("Kauft billige Uhren!")
            .click_secondary();
        wait_for_label(&mut harness, "Text kopieren");
        assert!(harness.query_by_label("Nachricht melden").is_none());
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label("Text kopieren").is_none()
        });

        let ctx = harness.ctx.clone();
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for(&mut harness, "the profile", |h| {
            h.query_by_role_and_label(Role::Button, "Blockieren")
                .is_some()
        });
        wait_until_idle(&mut harness);
        assert!(
            harness
                .query_by_role_and_label(Role::Button, "Melden")
                .is_none()
        );
    }

    /// Jonas's profile has "Melden" beside "Blockieren": the report takes
    /// the profile's place and goes to the person's route.
    #[test]
    fn a_person_is_reported_from_their_profile() {
        let _config = TempConfig::new("report-account");
        let sent: Sent = Arc::default();
        let api = api(&sent);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for(&mut harness, "the profile", |h| {
            h.query_by_role_and_label(Role::Button, "Blockieren")
                .is_some()
        });
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Melden");
        wait_for_label(
            &mut harness,
            "Meldung zu Jonas. Sie geht an den Betreiber. Er sieht das Profil so, wie es jetzt ist.",
        );
        assert!(harness.query_by_label("Nachricht senden").is_none());
        click_role(&mut harness, Role::RadioButton, "Belästigung");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Melden");
        let line = format!("POST /users/{JONAS}/reports");
        wait_for(&mut harness, "the report", |_| {
            sent_to(&sent, &line).is_some()
        });
        assert_eq!(
            sent_to(&sent, &line).as_deref(),
            Some(r#"{"reason":"harassment"}"#)
        );
        wait_for_label(&mut harness, "Danke, der Betreiber sieht es sich an.");
        harness.get_by_role_and_label(Role::Button, "Jonas blockieren");
        // The footer's "Schließen", not the header's square ✕.
        click_node(&mut harness, "Schließen", |h| {
            h.query_all_by_role_and_label(Role::Button, "Schließen")
                .find(|n| n.rect().width() > n.rect().height() + 0.5)
                .map(id_of)
        });
        wait_for(&mut harness, "the dialog to close", |h| {
            h.query_by_label("Danke, der Betreiber sieht es sich an.")
                .is_none()
        });
        assert!(sent_to(&sent, &format!("PUT /users/me/blocks/{JONAS}")).is_none());
    }

    /// "An Moderation melden" (GEL-136) is its own entry beside "Nachricht
    /// melden", on Jonas's message only. Its dialog says who sees it and
    /// shows the message; the flag goes to the message's flag route and
    /// closes with the moderators' thanks, not the operator's.
    #[test]
    fn a_message_is_flagged_to_the_moderators() {
        let _config = TempConfig::new("report-flag");
        let sent: Sent = Arc::default();
        let api = api(&sent);
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Bitte nicht.");
        wait_until_idle(&mut harness);
        harness.get_by_label("Bitte nicht.").click_secondary();
        wait_for_label(&mut harness, "Text kopieren");
        assert!(harness.query_by_label("An Moderation melden").is_none());
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label("Text kopieren").is_none()
        });

        harness
            .get_by_label("Kauft billige Uhren!")
            .click_secondary();
        wait_for_label(&mut harness, "An Moderation melden");
        harness.get_by_role_and_label(Role::MenuItem, "Nachricht melden");
        click_role(&mut harness, Role::MenuItem, "An Moderation melden");
        wait_for_label(
            &mut harness,
            "Die Moderation dieses Servers sieht die Meldung, nicht der Betreiber.",
        );
        harness.get_by_label("Jonas: Kauft billige Uhren!");
        click_role(&mut harness, Role::RadioButton, "Spam");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Melden");
        let line = format!("POST /messages/{HIS}/flags");
        wait_for(&mut harness, "the flag", |_| {
            sent_to(&sent, &line).is_some()
        });
        assert_eq!(
            sent_to(&sent, &line).as_deref(),
            Some(r#"{"reason":"spam"}"#)
        );
        wait_for_label(&mut harness, "Danke, die Moderation sieht es sich an.");
        assert!(
            harness
                .query_by_label("Danke, der Betreiber sieht es sich an.")
                .is_none()
        );
        assert!(sent_to(&sent, &format!("POST /messages/{HIS}/reports")).is_none());
    }

    /// The owner's server menu on a v0.20 server has no "Server melden"
    /// (GEL-136).
    #[test]
    fn the_owner_cannot_report_their_server() {
        let _config = TempConfig::new("report-server-owner");
        let sent: Sent = Arc::default();
        let api = api(&sent);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Servereinstellungen");
        assert!(harness.query_by_label("Server melden").is_none());
    }

    /// A member's server menu has "Server melden" (GEL-136): it opens the
    /// report dialog for the server, which goes to the server's report
    /// route.
    #[test]
    fn a_member_reports_the_server_from_its_menu() {
        use crate::app::testkit::member_workspace;

        let _config = TempConfig::new("report-server-member");
        let sent: Sent = Arc::default();
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                "operator": false, "server_version": "0.20.0"
            }))),
            ("POST", p) if p.ends_with("/reports") => {
                log.lock()
                    .push((format!("{method} {path}"), body.to_owned()));
                Some(Reply::status(
                    201,
                    json!({"id": "00000000-0000-4000-8000-0000000000e2",
                           "created_at": "2026-11-11T10:00:00Z"}),
                ))
            }
            _ => member_workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Server melden");
        click_role(&mut harness, Role::Button, "Server melden");
        wait_for_label(
            &mut harness,
            "Meldung zu Wohnzimmer. Sie geht an den Betreiber.",
        );
        click_role(&mut harness, Role::RadioButton, "Spam");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Melden");
        let line = format!("POST /servers/{HOME}/reports");
        wait_for(&mut harness, "the report", |_| {
            sent_to(&sent, &line).is_some()
        });
        assert_eq!(
            sent_to(&sent, &line).as_deref(),
            Some(r#"{"reason":"spam"}"#)
        );
        wait_for_label(&mut harness, "Danke, die Meldung ist beim Betreiber.");
    }

    #[test]
    fn details_are_checked_like_the_web() {
        assert_eq!(validate_details("", ReportReason::Spam), None);
        assert_eq!(
            validate_details("  ", ReportReason::Other),
            Some("required")
        );
        assert_eq!(
            validate_details("Zeile 1\nZeile 2", ReportReason::Other),
            None
        );
        assert_eq!(
            validate_details(&"x".repeat(1001), ReportReason::Spam),
            Some("too_long")
        );
        assert_eq!(
            validate_details("a\u{0}", ReportReason::Spam),
            Some("invalid")
        );
    }
}
