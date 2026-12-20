//! Server settings "Sicherheit" (GEL-154): the mention limit per message,
//! the words a member's name may not contain, and how long new members
//! and young accounts wait before they write (GEL-157), for
//! `manage_server`.
//! The same answer names the members whose name holds a blocked word,
//! which Mitglieder marks for `manage_server` and `moderate_members`.

use egui::{Ui, pos2};
use gelabber_client::{ApiError, ServerSafety, ServerSafetyBody};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::Load;
use crate::rules::{Failure, FormErrors, field_message};
use crate::screens::auth::form_error;
use crate::screens::settings::controls::{self, Status};
use crate::task::{Pending, poll};
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::field::layout_unit;
use crate::widgets::{Button, InlineStatus, TextField};

/// `.settings-form`: max-width 560.
const FORM_WIDTH: f32 = 560.0;
/// The form's fields in focus order, for a refused save.
const FIELDS: [&str; 4] = [
    "mention_limit",
    "blocked_name_words",
    "wait_minutes",
    "min_account_age_days",
];
/// The server's bounds (`server_safety`).
const MENTIONS: std::ops::RangeInclusive<u16> = 5..=100;
const WORDS_MAX: usize = 100;
const WORD_MAX: usize = 32;

/// The form as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Form {
    /// The limit's digits; empty for no limit.
    mentions: String,
    /// One word per line.
    words: String,
    /// One of [`ServerSafety::WAIT_MINUTES`]; `None`: off.
    wait: Option<u16>,
    /// One of [`ServerSafety::ACCOUNT_AGE_DAYS`]; `None`: off.
    age: Option<u16>,
}

impl Form {
    fn of(safety: &ServerSafety) -> Self {
        Self {
            mentions: safety
                .mention_limit
                .map(|n| n.to_string())
                .unwrap_or_default(),
            words: safety.blocked_name_words.join("\n"),
            wait: safety.wait_minutes,
            age: safety.min_account_age_days,
        }
    }
}

/// The words as the server keeps them: trimmed, lowercased, no empty
/// lines, each once, in the order typed.
fn words(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in raw.lines().map(|l| l.trim().to_lowercase()) {
        if !word.is_empty() && !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

/// The body the form sends, or each field's code where the server would
/// refuse it (its `validation_failed` fields).
fn body(form: &Form) -> Result<ServerSafetyBody, Vec<(&'static str, &'static str)>> {
    let mut refused = Vec::new();
    let mentions = form.mentions.trim();
    let mention_limit = if mentions.is_empty() {
        None
    } else {
        match mentions.parse::<u16>() {
            Ok(n) if MENTIONS.contains(&n) => Some(n),
            _ => {
                refused.push(("mention_limit", "invalid"));
                None
            }
        }
    };
    let blocked_name_words = words(&form.words);
    if blocked_name_words.len() > WORDS_MAX {
        refused.push(("blocked_name_words", "too_many"));
    } else if blocked_name_words
        .iter()
        .any(|w| w.chars().count() > WORD_MAX)
    {
        refused.push(("blocked_name_words", "too_long"));
    } else if blocked_name_words
        .iter()
        .any(|w| w.chars().any(char::is_control))
    {
        refused.push(("blocked_name_words", "invalid"));
    }
    if refused.is_empty() {
        Ok(ServerSafetyBody {
            mention_limit,
            blocked_name_words,
            wait_minutes: form.wait,
            min_account_age_days: form.age,
        })
    } else {
        Err(refused)
    }
}

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Safety {
    safety: Option<Result<ServerSafety, ApiError>>,
    load: Load<ServerSafety>,
    /// The draft; `None` follows what the server holds.
    form: Option<Form>,
    errors: FormErrors,
    save: Load<ServerSafety>,
    status: Status,
}

impl Safety {
    /// The members whose name holds a blocked word; none until read.
    pub(super) fn flagged(&self) -> &[Uuid] {
        match &self.safety {
            Some(Ok(safety)) => &safety.flagged_members,
            _ => &[],
        }
    }
}

fn reload(app: &crate::app::AppCtx, s: &mut Safety, server: Uuid) {
    let http = app.client.http().clone();
    s.load = Some(Pending::spawn(app.client, async move {
        http.server_safety(server).await
    }));
}

/// Reads the limits once the page opens, for whom may (`reads`:
/// `manage_server` or `moderate_members`), and takes the answers.
pub(super) fn poll_loads(
    ui: &Ui,
    app: &crate::app::AppCtx,
    s: &mut Safety,
    server: Uuid,
    reads: bool,
) {
    if !reads {
        return;
    }
    if s.safety.is_none() && s.load.is_none() {
        reload(app, s, server);
    }
    if let Some(result) = poll(&mut s.load) {
        s.safety = Some(result);
    }
    if let Some(result) = poll(&mut s.save) {
        match result {
            Ok(safety) => {
                s.safety = Some(Ok(safety));
                s.form = None;
                s.status.success(ui, common::saved());
            }
            Err(e) => s.errors.from_failure(&Failure::from_api(&e), &FIELDS),
        }
    }
    if s.load.is_some() || s.save.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// The section's body under its heading.
pub(super) fn section(ui: &mut Ui, app: &crate::app::AppCtx, s: &mut Safety, server: Uuid) {
    let width = ui.available_width().min(FORM_WIDTH);
    controls::column(ui, width, |ui| form(ui, app, s, server));
}

fn form(ui: &mut Ui, app: &crate::app::AppCtx, s: &mut Safety, server: Uuid) {
    let saved = match &s.safety {
        Some(Ok(safety)) => Form::of(safety),
        Some(Err(_)) => {
            let pending = s.load.is_some();
            if crate::widgets::load_error(ui, texts::safety_load_failed(), pending) && !pending {
                reload(app, s, server);
            }
            return;
        }
        None => {
            controls::hint(ui, texts::safety_loading());
            return;
        }
    };
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let mut form = s.form.clone().unwrap_or_else(|| saved.clone());
    let saving = s.save.is_some();
    let mut edited = false;

    let field = TextField::new(("server-settings", "mention-limit"), &mut form.mentions)
        .label(texts::safety_mention_label())
        .hint(Some(texts::safety_mention_hint()))
        .error(s.errors.field("mention_limit"))
        .char_limit(3)
        .show(ui);
    if field.response.changed() {
        edited = true;
        s.errors.clear_field("mention_limit");
    }
    ui.add_space(space::S5);

    // The words: label, the field, then its hint or its error.
    controls::paint(
        ui,
        ui.cursor().min,
        texts::safety_words_label(),
        text::UI,
        c.text,
    );
    ui.add_space(layout_unit(text::UI.line_px()) + space::S1_5);
    let words_error = s.errors.field("blocked_name_words").map(str::to_owned);
    let words_field = controls::textarea(
        ui,
        ("server-settings", "blocked-name-words"),
        texts::safety_words_label(),
        &mut form.words,
        120.0,
        words_error.is_some(),
    );
    if words_field.changed() {
        edited = true;
        s.errors.clear_field("blocked_name_words");
    }
    let note = words_error.as_deref().unwrap_or(texts::safety_words_hint());
    ui.ctx()
        .accesskit_node_builder(words_field.id, |node| node.set_description(note));
    ui.add_space(space::S1_5);
    controls::paragraph(
        ui,
        note,
        text::META,
        if words_error.is_some() {
            c.danger
        } else {
            c.muted
        },
        width,
    );
    ui.add_space(space::S5);

    // Raid protection (GEL-157): the two waits, "Aus" first.
    let waits = ServerSafety::WAIT_MINUTES.map(|m| (m, wait_name(m).unwrap_or_default()));
    edited |= choice(
        ui,
        "wait_minutes",
        (texts::safety_wait_label(), texts::safety_wait_hint()),
        &waits,
        &mut form.wait,
    );
    ui.add_space(space::S5);
    let ages = ServerSafety::ACCOUNT_AGE_DAYS.map(|d| (d, age_name(d).unwrap_or_default()));
    edited |= choice(
        ui,
        "min_account_age_days",
        (texts::safety_age_label(), texts::safety_age_hint()),
        &ages,
        &mut form.age,
    );
    ui.add_space(space::S5);

    form_error(ui, &s.errors);
    let dirty = form != saved;
    let mut submit = field.submitted;
    controls::row(ui, 12.0, 36.0, |ui| {
        submit |= ui
            .add(
                Button::new(common::save())
                    .primary()
                    .disabled(!dirty)
                    .pending(saving.then_some(texts::general_saving())),
            )
            .clicked();
        let status = s.status.current(ui);
        if !dirty && !saving && status.is_none() {
            controls::paint(
                ui,
                pos2(ui.cursor().min.x, ui.max_rect().center().y - 9.0),
                texts::general_unchanged(),
                controls::HINT,
                c.muted,
            );
        }
        if let Some((m, t)) = status {
            ui.add(InlineStatus::new(Some(&m), t));
        }
    });
    if edited {
        s.status.clear();
    }
    if submit && dirty && !saving {
        match body(&form) {
            Ok(body) => {
                s.status.clear();
                let http = app.client.http().clone();
                s.save = Some(Pending::spawn(app.client, async move {
                    http.put_server_safety(server, &body).await
                }));
            }
            Err(refused) => s.errors.set_fields(
                refused
                    .into_iter()
                    .map(|(field, code)| (field, field_message(field, code)))
                    .collect(),
            ),
        }
    }
    // The fields keep the focus they have.
    s.errors.focus = None;
    s.form = (form != saved).then_some(form);
}

/// A labelled select of `choices` after "Aus", with its hint under it;
/// whether the choice changed. `field` names it to the server.
fn choice(
    ui: &mut Ui,
    field: &'static str,
    (label, hint): (&str, &str),
    choices: &[(u16, &str)],
    value: &mut Option<u16>,
) -> bool {
    let options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::safety_off().to_owned()))
            .chain(
                choices
                    .iter()
                    .map(|(n, l)| (n.to_string(), (*l).to_owned())),
            )
            .collect();
    let mut picked = value.map(|n| n.to_string()).unwrap_or_default();
    let changed = labelled_select(
        ui,
        ("safety", field),
        (label, Some(hint)),
        &options,
        &mut picked,
    );
    if changed {
        *value = picked.parse().ok();
    }
    changed
}

/// A select under its label, with its hint below.
pub(super) fn labelled_select(
    ui: &mut Ui,
    id: (&'static str, &'static str),
    (label, hint): (&str, Option<&str>),
    options: &[(String, String)],
    picked: &mut String,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    controls::paint(ui, ui.cursor().min, label, text::UI, c.text);
    ui.add_space(layout_unit(text::UI.line_px()) + space::S1_5);
    // The select's own response is not handed out; its id is the next
    // automatic one.
    let select_id = ui.next_auto_id();
    let changed = controls::select(ui, id, options, picked);
    ui.ctx().accesskit_node_builder(select_id, |node| {
        node.set_label(label);
        if let Some(hint) = hint {
            node.set_description(hint);
        }
    });
    if let Some(hint) = hint {
        ui.add_space(space::S1_5);
        controls::paragraph(ui, hint, text::META, c.muted, width);
    }
    changed
}

/// A waiting period the server takes by its label, "5 Minuten"; also
/// for the audit log.
pub(super) fn wait_name(minutes: u16) -> Option<&'static str> {
    Some(match minutes {
        5 => texts::safety_5_minutes(),
        10 => texts::safety_10_minutes(),
        60 => texts::safety_1_hour(),
        1440 => texts::safety_1_day(),
        _ => return None,
    })
}

/// An account age the server takes by its label, "7 Tage".
pub(super) fn age_name(days: u16) -> Option<&'static str> {
    Some(match days {
        1 => texts::safety_1_day(),
        7 => texts::safety_7_days(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(mentions: &str, words: &str) -> Form {
        Form {
            mentions: mentions.into(),
            words: words.into(),
            wait: None,
            age: None,
        }
    }

    /// The words go as the server keeps them; an empty limit is none.
    #[test]
    fn the_form_sends_what_the_server_keeps() {
        let sent = body(&form(" ", "  Spam \n\nspam\nGRATIS\n")).expect("valid");
        assert_eq!(
            sent,
            ServerSafetyBody {
                mention_limit: None,
                blocked_name_words: vec!["spam".into(), "gratis".into()],
                wait_minutes: None,
                min_account_age_days: None,
            }
        );
        assert_eq!(body(&form("20", "")).unwrap().mention_limit, Some(20));
    }

    /// GEL-157: every wait the server takes has its label.
    #[test]
    fn every_wait_has_its_label() {
        assert!(
            ServerSafety::WAIT_MINUTES
                .iter()
                .all(|m| wait_name(*m).is_some())
        );
        assert!(
            ServerSafety::ACCOUNT_AGE_DAYS
                .iter()
                .all(|d| age_name(*d).is_some())
        );
        assert_eq!(wait_name(7), None);
    }

    /// GEL-157: the two waits go as chosen, and as `null` when off; what
    /// the server holds comes back into the form.
    #[test]
    fn the_form_sends_the_waits() {
        let chosen = Form {
            wait: Some(10),
            age: Some(7),
            ..form("", "")
        };
        let sent = body(&chosen).expect("valid");
        assert_eq!(
            (sent.wait_minutes, sent.min_account_age_days),
            (Some(10), Some(7))
        );
        let off = body(&form("", "")).expect("valid");
        assert_eq!((off.wait_minutes, off.min_account_age_days), (None, None));
        let held = ServerSafety {
            wait_minutes: Some(1440),
            min_account_age_days: Some(1),
            ..ServerSafety::default()
        };
        assert_eq!(
            (Form::of(&held).wait, Form::of(&held).age),
            (Some(1440), Some(1))
        );
    }

    /// What the server refuses is said at the field before sending.
    #[test]
    fn the_form_refuses_what_the_server_would() {
        for limit in ["4", "101", "zwanzig", "-5"] {
            assert_eq!(
                body(&form(limit, "")).unwrap_err(),
                [("mention_limit", "invalid")],
                "{limit}"
            );
        }
        assert!(body(&form("5", "")).is_ok());
        assert!(body(&form("100", "")).is_ok());
        let many: String = (0..101).map(|i| format!("wort{i}\n")).collect();
        assert_eq!(
            body(&form("", &many)).unwrap_err(),
            [("blocked_name_words", "too_many")]
        );
        assert_eq!(
            body(&form("", &"a".repeat(33))).unwrap_err(),
            [("blocked_name_words", "too_long")]
        );
        assert_eq!(
            body(&form("", "sp\u{7}am")).unwrap_err(),
            [("blocked_name_words", "invalid")]
        );
    }

    /// Each refusal has its sentence, in both languages.
    #[test]
    fn the_refusals_have_their_sentences() {
        assert_eq!(
            field_message("mention_limit", "invalid"),
            "Gib eine Zahl von 5 bis 100 ein oder lass das Feld leer."
        );
        assert_eq!(
            field_message("blocked_name_words", "too_many"),
            "Höchstens 100 Wörter."
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            field_message("blocked_name_words", "too_long"),
            "A word can have at most 32 characters."
        );
    }
}
