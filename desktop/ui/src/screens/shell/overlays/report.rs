//! The report dialog ("Server melden" of components/DirectoryDialogs.tsx,
//! generalised in GEL-131): a reason and details that go to the instance's
//! operator, about a server, a message or a person. A message in a server
//! can go to that server's moderators instead (GEL-136): the dialog asks. A
//! server's report and one to the moderators close with a toast; the
//! operator's of a message or a person thanks and offers to block them.

use egui::{Sense, Ui, vec2};
use gelabber_client::{ApiError, OpState, ReportBody, ReportFiled, ReportReason};
use gelabber_i18n::{common, discovery as texts};
use uuid::Uuid;

use super::confirm::Question;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message};
use crate::screens::settings::controls::{self, TextareaExtras};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, ButtonVariant, FormError, Modal, field, float};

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

/// What is reported, with the name the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A directory listing.
    Server { id: Uuid, name: String },
    /// A message of someone else; `name` is its author's, `excerpt` its
    /// text in one line. `moderated`: the server's moderators can see it
    /// instead of the operator.
    Message {
        id: Uuid,
        author: Uuid,
        name: String,
        excerpt: String,
        moderated: bool,
    },
    /// A person other than the reporter; `server`: where they are reported
    /// from, whose values the report keeps too (GEL-94).
    Account {
        id: Uuid,
        name: String,
        server: Option<Uuid>,
    },
}

/// Who gets the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Audience {
    Moderators,
    Operator,
}

/// In the order the dialog lists them.
const AUDIENCES: [Audience; 2] = [Audience::Moderators, Audience::Operator];

impl Audience {
    fn label(self) -> &'static str {
        match self {
            Self::Moderators => texts::report_to_moderators(),
            Self::Operator => texts::report_to_operator(),
        }
    }
}

impl Target {
    fn id(&self) -> Uuid {
        match self {
            Self::Server { id, .. } | Self::Message { id, .. } | Self::Account { id, .. } => *id,
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Self::Server { .. } => texts::report_title(),
            Self::Message { .. } => texts::report_title_message(),
            Self::Account { .. } => texts::report_title_account(),
        }
    }

    /// What the title is about.
    fn subject(&self) -> &str {
        match self {
            Self::Server { name, .. } | Self::Message { name, .. } | Self::Account { name, .. } => {
                name
            }
        }
    }

    /// The reporter chooses who sees it.
    fn moderated(&self) -> bool {
        matches!(
            self,
            Self::Message {
                moderated: true,
                ..
            }
        )
    }

    /// Who sees what of someone's, under the form, where there is no choice.
    fn note(&self) -> Option<&'static str> {
        match self {
            Self::Message { .. } if !self.moderated() => Some(texts::report_lead_message()),
            Self::Account { .. } => Some(texts::report_lead_account()),
            _ => None,
        }
    }

    /// The message the form shows: author and excerpt.
    fn quote(&self) -> Option<(&str, &str)> {
        match self {
            Self::Message { name, excerpt, .. } => Some((name, excerpt)),
            _ => None,
        }
    }

    /// The toast a report to `audience` closes with; `None`: the thanks
    /// instead.
    fn sent(&self, audience: Audience) -> Option<&'static str> {
        match (self, audience) {
            (Self::Server { .. }, _) => Some(texts::report_sent()),
            (_, Audience::Moderators) => Some(texts::flag_sent()),
            _ => None,
        }
    }

    /// The person the thanks offer to block.
    fn person(&self) -> Option<(Uuid, &str)> {
        match self {
            Self::Server { .. } => None,
            Self::Message { author, name, .. } => Some((*author, name)),
            Self::Account { id, name, .. } => Some((*id, name)),
        }
    }
}

pub struct ReportDialog {
    target: Target,
    audience: Audience,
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
            audience: if target.moderated() {
                Audience::Moderators
            } else {
                Audience::Operator
            },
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
/// (`SubmitButton`'s `cooldown`). While something that has to be chosen is
/// not (`ready`), it cannot be pressed. Returns (cancel, submit).
pub(crate) fn buttons(
    ui: &mut Ui,
    submit: &str,
    sending: &str,
    ready: bool,
    pending: bool,
    cooldown: u64,
) -> (bool, bool) {
    crate::widgets::modal::footer(ui, |ui| {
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
                    .disabled(!ready)
                    .pending(pending.then_some(sending)),
            )
            .clicked()
        };
        let cancel = ui.add(Button::new(common::cancel()).ghost()).clicked();
        (cancel, sent)
    })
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
            Ok(_) if let Some(toast) = d.target.sent(d.audience) => {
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
    let target = d.target.clone();
    let mut modal = Modal::new(("report", target.id()), target.title()).about(target.subject());
    if !d.filed && target.quote().is_none() {
        modal = modal.rows();
    }
    let output = modal.show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = space::S3;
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
    crate::widgets::modal::footer(ui, |ui| {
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
    })
}

/// The reasons, the details and the buttons. True once cancelled.
fn form(ui: &mut Ui, app: &AppCtx, d: &mut ReportDialog) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let pending = d.pending.is_some();
    if let Some((name, excerpt)) = d.target.quote() {
        quote(ui, name, excerpt);
    }
    let width = ui.available_width();
    let small = |ui: &mut Ui, words: &str, color, role| {
        let block = Block::wrapped(ui, words, text::META, color, width);
        let (rect, response) = ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
        block.paint(ui.painter(), rect.min);
        crate::widgets::announce(&response, role, words);
    };
    if d.target.moderated() {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = space::S1_5;
            field::label(ui, texts::report_who());
            let names = AUDIENCES.map(Audience::label);
            let chosen = AUDIENCES.iter().position(|a| *a == d.audience);
            if let Some(at) = float::strip(ui, "report-who", &names, chosen).filter(|_| !pending) {
                d.audience = AUDIENCES[at];
            }
        });
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for reason in REASONS {
            let checked = d.reason == Some(reason);
            if float::choice(ui, reason_label(reason), None, checked, false) {
                d.reason = Some(reason);
                d.errors.clear_field("details");
                d.errors.clear_field("reason");
            }
        }
        if let Some(error) = d.errors.field("reason") {
            ui.add_space(space::S1);
            small(ui, error, c.danger, egui::Role::Alert);
        }
    });
    // "Sonstiges" says nothing without it.
    let needed = d.reason == Some(ReportReason::Other);
    let ask = match needed {
        true => texts::report_details_needed(),
        false => texts::report_details(),
    };
    let error = d.errors.field("details").map(str::to_owned);
    let response = controls::textarea_with(
        ui,
        "report-details",
        ask,
        &mut d.details,
        64.0,
        error.is_some(),
        TextareaExtras {
            placeholder: Some(ask),
            char_limit: Some(DETAILS_MAX),
            ..TextareaExtras::default()
        },
    );
    if response.changed() {
        d.errors.clear_field("details");
    }
    if let Some(error) = &error {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(error.as_str()));
        small(ui, error, c.danger, egui::Role::Alert);
    }
    if let Some(note) = d.target.note() {
        small(ui, note, c.muted, egui::Role::Label);
    }
    form_error(ui, &d.errors);
    let cooldown = d.errors.cooldown();
    let (cancel, sent) = buttons(
        ui,
        texts::report_submit(),
        texts::report_sending(),
        d.reason.is_some(),
        pending,
        cooldown,
    );
    if sent && !pending {
        submit(app, d);
    }
    cancel
}

/// The flagged message: its author over its text, with a bar on the left as
/// a quote has.
fn quote(ui: &mut Ui, name: &str, excerpt: &str) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let inner = (width - space::S3).max(0.0);
    let author = Block::single(ui, name, text::UI.weight(600.0), c.text);
    let body = Block::wrapped(ui, excerpt, text::BODY, c.muted, inner);
    let height = author.height() + 2.0 + body.height();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    let bar = rect.with_max_x(rect.left() + 2.0);
    painter.rect_filled(bar, 1.0, c.border_strong);
    let x = rect.left() + space::S3;
    author.paint(painter, egui::pos2(x, rect.top()));
    body.paint(painter, egui::pos2(x, rect.top() + author.height() + 2.0));
    crate::widgets::announce(&response, egui::Role::Label, &format!("{name}: {excerpt}"));
}

fn submit(app: &AppCtx, d: &mut ReportDialog) {
    let Some(reason) = d.reason else {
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
        server_id: match d.target {
            Target::Account { server, .. } => server,
            _ => None,
        },
    };
    let http = app.client.http().clone();
    let (target, audience) = (d.target.clone(), d.audience);
    d.pending = Some(Pending::spawn(app.client, async move {
        match target {
            Target::Server { id, .. } => http.report_listing(id, &body).await,
            Target::Message { id, .. } if audience == Audience::Moderators => {
                http.flag_message(id, &body).await
            }
            Target::Message { id, .. } => http.report_message(id, &body).await,
            Target::Account { id, .. } => http.report_user(id, &body).await,
        }
    }));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use super::*;
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, LENA, Reply, click_node, click_role, id_of, launcher, wait_for,
        wait_for_label, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::chat::tests_menu::open_group;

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
                    "operator": false, "server_version": env!("CARGO_PKG_VERSION")
                }))),
                ("GET", p) if p == format!("/servers/{HOME}") => {
                    let mut detail = workspace(method, path)?.body;
                    detail["members"].as_array_mut()?.push(json!({
                        "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                        "avatar_url": null,
                        "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": []
                    }));
                    Some(Reply::json(detail))
                }
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                    Some(Reply::json(json!({
                        "messages": [
                            message(HIS, JONAS, "Jonas", "Kauft **billige** Uhren!", 1),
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

    /// The menu of Lena's own message has no "Melden"; Jonas's has one, and
    /// for the operator it goes to the message's report route. The thanks offer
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
        // Mine has nothing under "Mehr", where the reports are.
        wait_for_label(&mut harness, "Kopieren");
        assert!(harness.query_by_label("Mehr").is_none());
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label("Kopieren").is_none()
        });

        harness
            .get_by_label("Kauft billige Uhren!")
            .click_secondary();
        open_group(&mut harness, "Mehr", "Melden");
        click_role(&mut harness, Role::MenuItem, "Melden");
        wait_for_label(&mut harness, "Betreiber von Gelabber");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::RadioButton, "Betreiber von Gelabber");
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

    /// Jonas's card has "Melden" under "Mehr": the report takes the card's
    /// place and goes to the person's route.
    #[test]
    fn a_person_is_reported_from_their_profile() {
        let _config = TempConfig::new("report-account");
        let sent: Sent = Arc::default();
        let api = api(&sent);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        let card = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_by_role_and_label(Role::Heading, "Profil von Jonas")
                .is_some()
        };
        wait_for(&mut harness, "the card", card);
        super::super::person_card::testing::choose(&mut harness, "Melden");
        wait_for_label(
            &mut harness,
            "Der Betreiber sieht das Profil, wie es jetzt ist.",
        );
        assert!(!card(&harness));
        click_role(&mut harness, Role::RadioButton, "Belästigung");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Melden");
        let line = format!("POST /users/{JONAS}/reports");
        wait_for(&mut harness, "the report", |_| {
            sent_to(&sent, &line).is_some()
        });
        // From the server, whose values the report keeps too (GEL-94).
        let body: Value = serde_json::from_str(&sent_to(&sent, &line).unwrap()).unwrap();
        assert_eq!(body, json!({"reason": "harassment", "server_id": HOME}));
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

    /// "Melden" on a server's message asks who should see it, the
    /// moderators first (GEL-136), and shows the message; to them it goes to
    /// the message's flag route and closes with their thanks, not the
    /// operator's.
    #[test]
    fn a_message_is_flagged_to_the_moderators() {
        let _config = TempConfig::new("report-flag");
        let sent: Sent = Arc::default();
        let api = api(&sent);
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Bitte nicht.");
        wait_until_idle(&mut harness);
        harness
            .get_by_label("Kauft billige Uhren!")
            .click_secondary();
        open_group(&mut harness, "Mehr", "Melden");
        click_role(&mut harness, Role::MenuItem, "Melden");
        let moderators = "Moderation dieses Servers";
        wait_for(&mut harness, "who should see it", |h| {
            h.query_by_role_and_label(Role::RadioButton, moderators)
                .is_some()
        });
        let first = harness.get_by_role_and_label(Role::RadioButton, moderators);
        assert_eq!(first.accesskit_node().toggled(), Some(Toggled::True));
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

    /// The owner's server menu has no "Server melden" (GEL-136).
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
                "operator": false, "server_version": env!("CARGO_PKG_VERSION")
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
        crate::app::testkit::choose(&mut harness, &["Mehr", "Server melden"]);
        wait_for_label(&mut harness, "Was ist passiert?");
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
