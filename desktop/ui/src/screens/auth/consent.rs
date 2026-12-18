//! What creating an account asks for besides its fields (GEL-251), on
//! /register and the provider's name step (components/RegistrationConsent.tsx):
//! the minimum age to confirm, and the published pages it accepts.

use egui::{Id, Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::{ApiError, LegalPageKind, RegistrationMode, RegistrationStatus};
use gelabber_i18n::auth;

use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::task::{Pending, poll};
use crate::text::{self, Block, Rich};
use crate::theme::{Theme, space};
use crate::widgets::field::{field_id, layout_unit};
use crate::widgets::{Checkbox, Link, external, focus_ring, keyboard_focus, link};

#[derive(Default)]
pub struct Consent {
    /// `GET /api/auth/registration`: the mode and the minimum age.
    status: Option<RegistrationStatus>,
    request: Option<Pending<Result<RegistrationStatus, ApiError>>>,
    age_confirmed: bool,
}

impl Consent {
    /// Asks the server for its registration status.
    pub fn ask(&mut self, app: &AppCtx) {
        let http = app.client.http().clone();
        self.request = Some(Pending::spawn(app.client, async move {
            http.registration_status().await
        }));
    }

    pub fn poll(&mut self) {
        if let Some(Ok(status)) = poll(&mut self.request) {
            self.status = Some(status);
        }
    }

    pub fn mode(&self) -> Option<RegistrationMode> {
        self.status.map(|s| s.mode)
    }

    fn min_age(&self) -> Option<u8> {
        self.status.and_then(|s| s.min_age)
    }

    /// The box's error code before anything is sent.
    pub fn check(&self) -> Option<&'static str> {
        (self.min_age().is_some() && !self.age_confirmed).then_some("required")
    }

    /// What the request says: the terms count as accepted only where the
    /// form showed them.
    pub fn body(&self, app: &AppCtx) -> gelabber_client::Consent {
        let (terms, privacy) = pages(app);
        gelabber_client::Consent {
            accept_terms: terms.is_some() || privacy.is_some(),
            age_confirmed: self.age_confirmed,
        }
    }

    /// The server missed the age: the first question failed, or the
    /// operator has set a minimum age since. Asks again.
    pub fn refused(&mut self, app: &AppCtx, failure: &Failure) {
        if failure.fields.contains_key("age_confirmed") {
            self.ask(app);
        }
    }

    /// The box and the line about the pages, each followed by the form's gap.
    pub fn show(&mut self, ui: &mut Ui, app: &AppCtx, errors: &mut FormErrors) {
        let error = errors.field("age_confirmed").map(str::to_owned);
        if let Some(age) = self.min_age() {
            if age_row(
                ui,
                &auth::consent_age(age),
                self.age_confirmed,
                error.as_deref(),
            ) {
                self.age_confirmed = !self.age_confirmed;
                errors.clear_field("age_confirmed");
            }
            ui.add_space(space::S5);
        } else if let Some(error) = &error {
            error_line(ui, error);
            ui.add_space(space::S5);
        }
        let (terms, privacy) = pages(app);
        if accepted_pages(ui, terms.as_deref(), privacy.as_deref()) {
            ui.add_space(space::S5);
        }
    }
}

/// The published terms and privacy policy, in the interface's language
/// where the page has one.
fn pages(app: &AppCtx) -> (Option<String>, Option<String>) {
    let url = |kind: LegalPageKind| {
        let pages = app.public_pages.as_ref()?;
        let (_, page) = pages.legal.iter().find(|(k, _)| *k == kind)?;
        Some(app.client.http().url(page.path(gelabber_i18n::get())?))
    };
    (url(LegalPageKind::Terms), url(LegalPageKind::Privacy))
}

/// `Checkbox` (`.ui-choice-row`): the whole row, label included, is the
/// box, under the id the form's focus goes to. True when it was toggled.
fn age_row(ui: &mut Ui, label: &str, checked: bool, error: Option<&str>) -> bool {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    // 20px box, `gap: 12px`, then the label.
    let text_x = 20.0 + space::S3;
    let block = Block::wrapped(ui, label, text::UI, theme.c.text, width - text_x);
    let height = (block.height() + 2.0 * space::S1).max(36.0);
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let response = ui.interact(row, field_id("age_confirmed"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, label));
    if let Some(error) = error {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(error));
    }
    let mid = row.center().y;
    let check = Rect::from_min_size(pos2(row.left(), mid - 10.0), Vec2::splat(20.0));
    let mut shown = checked;
    ui.put(check, Checkbox::new(&mut shown).decorative());
    block.paint(
        ui.painter(),
        pos2(row.left() + text_x, mid - block.height() / 2.0),
    );
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), check, theme.radius.xs, &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if let Some(error) = error {
        error_line(ui, error);
    }
    response.clicked()
}

/// `.ui-field-error` under the box.
fn error_line(ui: &mut Ui, error: &str) {
    let theme = Theme::of(ui.ctx());
    ui.add_space(space::S1_5);
    let block = Block::wrapped(ui, error, text::META, theme.c.danger, ui.available_width());
    let size = Vec2::new(ui.available_width(), layout_unit(block.height()));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    block.paint(ui.painter(), rect.min);
}

/// The line under the form (`.auth-quiet`): "Wenn du ein Konto anlegst, akzeptierst du die
/// Nutzungsbedingungen und die Datenschutzerklärung", each a link to the
/// browser. False without a published page: no line.
fn accepted_pages(ui: &mut Ui, terms: Option<&str>, privacy: Option<&str>) -> bool {
    let template = match (terms, privacy) {
        (Some(_), Some(_)) => auth::consent_terms_and_privacy(),
        (Some(_), None) => auth::consent_terms(),
        (None, Some(_)) => auth::consent_privacy(),
        (None, None) => return false,
    };
    let theme = Theme::of(ui.ctx());
    let link_style = text::META.weight(500.0);
    let mut rich = Rich::new(text::META);
    let mut links = Vec::new();
    for (i, piece) in gelabber_i18n::pieces(template).into_iter().enumerate() {
        let url = match piece.tag {
            Some("terms") => terms,
            Some("privacy") => privacy,
            _ => None,
        };
        rich = match url {
            Some(url) => {
                links.push((i, piece.text.to_owned(), url.to_owned()));
                rich.push(piece.text, link_style, theme.c.accent_text)
            }
            None => rich.push(piece.text, text::META, theme.c.muted),
        };
    }
    let block = rich.wrap(ui.available_width()).layout(ui);
    let top_left = ui.cursor().min;
    super::layout::show_block(ui, &block);
    for (index, label, url) in links {
        let Some(rect) = block.section_rect(top_left, index) else {
            continue;
        };
        link::underline(
            ui.painter(),
            link_style,
            rect.top(),
            rect.left(),
            rect.right(),
            theme.c.accent_text,
        );
        let id = Id::unique(("gelabber-auth-consent", index));
        let response = Link::interact(ui, rect, id, &label);
        external::describe(&response);
        if response.clicked() {
            crate::platform::open_link(ui.ctx(), &url);
        }
    }
    true
}
