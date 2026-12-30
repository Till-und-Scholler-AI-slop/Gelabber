//! Toasts (components/Toasts.tsx, toasts.ts): short words after an action,
//! in the column of the notices ([`crate::notices`]). Info stays for 4s,
//! errors and a saved file's notice with its buttons for 10s. The pointer
//! on a toast or the focus in it holds its countdown.

use std::path::PathBuf;

use egui::{Id, Rect, Ui, Vec2, pos2, vec2};
use gelabber_client::{ApiError, Undo};
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::notices::{self, PAD, Rank};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{Button, IconButton};

/// `INFO_MS`, `ERROR_MS`.
const INFO: f64 = 4.0;
const ERROR: f64 = 10.0;
/// Long enough to read why the camera went off and press the button.
const CAMERA_OFF: f64 = 20.0;
/// The least a toast's text is wide beside its buttons.
const TEXT_MIN: f32 = 200.0;
/// Back from a hold, there is always a moment left to finish reading.
const RELEASE_MIN: f64 = 1.5;

#[derive(Clone, Debug, PartialEq)]
struct Toast {
    id: u64,
    text: String,
    error: bool,
    /// Seconds still to show while the countdown runs.
    left: f64,
    /// When `left` was last counted down; `None` before the first frame.
    counted: Option<f64>,
    hover: bool,
    focus: bool,
    /// Buttons such as "Ansehen": each label and what it does, in reading
    /// order.
    actions: Vec<(String, Action)>,
    /// The text size after Strg+Plus and its like, replaced by the next.
    text_size: bool,
}

/// What a toast's button does.
#[derive(Clone, Debug, PartialEq)]
enum Action {
    /// Opens an address in the app.
    Open(String),
    /// Copies a server fault's reference (GEL-216).
    Copy(String),
    /// Leaves the call (GEL-290).
    LeaveCall,
    /// Turns the camera on again without a background effect (GEL-184).
    CameraWithoutBackground,
    /// Puts back what a change replaced (GEL-195, GEL-225).
    Undo(Undo),
    /// Shows a new server's first steps again.
    ShowSteps(Uuid),
    /// Opens a saved file with its program (GEL-267).
    OpenFile(PathBuf),
    /// Shows a saved file in its folder.
    ShowFile(PathBuf),
}

/// A toast's button pressed this frame, for the app to carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum Acted {
    /// Open this address in the app.
    Open(String),
    /// Leave the call.
    LeaveCall,
    /// Turn the camera on again without a background effect.
    CameraWithoutBackground,
    /// Put back what a change replaced: a notification setting, read
    /// positions.
    Undo(Undo),
    /// Show a new server's first steps again.
    ShowSteps(Uuid),
}

impl Toast {
    fn held(&self) -> bool {
        self.hover || self.focus
    }
}

/// The composer drawn this frame, for what keeps clear of it.
pub fn set_anchor(ctx: &egui::Context, rect: Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(Id::unique("gelabber-toast-anchor"), (rect, frame)));
}

/// The composer drawn this frame, for what else keeps clear of it (the
/// floating view, GEL-147).
pub fn composer(ctx: &egui::Context) -> Option<Rect> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<(Rect, u64)>(Id::unique("gelabber-toast-anchor")))
        .filter(|(_, f)| *f == frame)
        .map(|(r, _)| r)
}

/// `toastText`: what an error toast says about `error`; `None` for a lost
/// session (the app is on its way to the login page).
pub fn error_text(error: &ApiError) -> Option<String> {
    let code = error.code();
    if code == "unauthenticated" {
        return None;
    }
    if code == "validation_failed"
        && let ApiError::Api { fields, .. } = error
        && let Some(fields) = fields.as_object()
    {
        let detail: Vec<String> = fields
            .iter()
            .filter_map(|(field, code)| Some(crate::rules::field_message(field, code.as_str()?)))
            .filter(|m| !m.is_empty())
            .collect();
        if !detail.is_empty() {
            return Some(detail.join(" "));
        }
    }
    Some(crate::rules::failure_message(
        &crate::rules::Failure::from_api(error),
        chrono::Utc::now(),
    ))
}

#[derive(Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next: u64,
}

impl Toasts {
    /// `notify(text)`: an info toast.
    pub fn notify(&mut self, text: impl Into<String>) {
        self.push(text.into(), false, Vec::new());
    }

    /// `notify(text, {action})`: an info toast with a button that opens
    /// `href` in the app (the web's action navigates).
    pub fn notify_action(
        &mut self,
        text: impl Into<String>,
        label: impl Into<String>,
        href: impl Into<String>,
    ) {
        self.push(
            text.into(),
            false,
            vec![(label.into(), Action::Open(href.into()))],
        );
    }

    /// The notice that the app joined the call again after a crash or an
    /// update restart, with "Verlassen" (GEL-290).
    pub fn call_resumed(&mut self, text: String) {
        self.push(
            text,
            false,
            vec![(
                gelabber_i18n::voice::call_leave().to_owned(),
                Action::LeaveCall,
            )],
        );
    }

    /// The camera went off because its background effect ended, with "Ohne
    /// Effekt einschalten" (GEL-184).
    pub fn camera_off_for_background(&mut self, problem: gelabber_call::BackgroundProblem) {
        use gelabber_i18n::voice::{camera_off_for_background, camera_without_background};
        self.push(
            camera_off_for_background(problem.text()),
            false,
            vec![(
                camera_without_background().to_owned(),
                Action::CameraWithoutBackground,
            )],
        );
        if let Some(toast) = self.items.last_mut() {
            toast.left = CAMERA_OFF;
        }
    }

    /// A change went through (GEL-195, GEL-225): `text` with
    /// "Rückgängig", which puts back what `undo` holds.
    pub fn undoable(&mut self, text: impl Into<String>, undo: Undo) {
        self.push(
            text.into(),
            false,
            vec![(
                gelabber_i18n::notifications::undo().to_owned(),
                Action::Undo(undo),
            )],
        );
    }

    /// `server`'s first steps were hidden, with "Rückgängig".
    pub fn steps_hidden(&mut self, server: Uuid) {
        self.push(
            gelabber_i18n::servers::first_steps_hidden().to_owned(),
            false,
            vec![(
                gelabber_i18n::notifications::undo().to_owned(),
                Action::ShowSteps(server),
            )],
        );
    }

    /// Whether a toast still offers to undo `undo`.
    pub fn offers(&self, undo: &Undo) -> bool {
        let offered = |action: &Action| matches!(action, Action::Undo(held) if held == undo);
        self.items
            .iter()
            .any(|toast| toast.actions.iter().any(|(_, action)| offered(action)))
    }

    /// "Rückgängig" of a deleted message stands exactly as long as it helps.
    pub fn while_deletable(&mut self, deletable: impl Fn(uuid::Uuid) -> bool) {
        self.items.retain_mut(|toast| {
            let deleted = toast.actions.iter().find_map(|(_, action)| match action {
                Action::Undo(Undo::Deleted(id)) => Some(*id),
                _ => None,
            });
            let Some(id) = deleted else { return true };
            toast.left = ERROR;
            deletable(id)
        });
    }

    /// The text size after Strg+Plus, Strg+Minus or Strg+0 (GEL-259): one
    /// toast, the newest size in place of the one before.
    pub fn text_size(&mut self, text: String) {
        self.items.retain(|t| !t.text_size);
        let next = self.next;
        self.push(text, false, Vec::new());
        if self.next != next
            && let Some(toast) = self.items.last_mut()
        {
            toast.text_size = true;
        }
    }

    /// The notices queued on the context since the last pass
    /// ([`crate::platform::files::notice`]): where a save went or why not,
    /// a link the system could not open.
    pub fn take_queued(&mut self, ctx: &egui::Context) {
        use crate::platform::files::Notice;
        for notice in crate::platform::files::take_notices(ctx) {
            match notice {
                Notice::Info(text) => self.notify(text),
                Notice::Failed(text) => self.error(text),
                Notice::Saved(path) => self.saved(path),
                Notice::Open(path) => crate::platform::open_file(ctx, &path),
            }
        }
    }

    /// Where a file was saved, with "Öffnen" where opening it only shows
    /// it ([`crate::platform::opens`]) and "Ordner öffnen" (GEL-267); as
    /// long as an error, for the time to press one.
    pub fn saved(&mut self, path: PathBuf) {
        use gelabber_i18n::app as texts;
        let text = texts::file_saved_to(&path.display().to_string());
        let mut actions = Vec::new();
        if crate::platform::opens(&path) {
            actions.push((
                texts::file_open().to_owned(),
                Action::OpenFile(path.clone()),
            ));
        }
        actions.push((texts::file_show_folder().to_owned(), Action::ShowFile(path)));
        self.push(text, false, actions);
        if let Some(toast) = self.items.last_mut() {
            toast.left = ERROR;
        }
    }

    /// `notifyError`: an error toast with the warning icon.
    pub fn error(&mut self, text: impl Into<String>) {
        self.push(text.into(), true, Vec::new());
    }

    /// `notifyError(error, failed)`: `failed` names the change that did not
    /// happen ("Nachricht nicht gelöscht."), the error says why; `gone`
    /// replaces the generic text for a `not_found`.
    pub fn failure(&mut self, failed: &str, gone: Option<&str>, error: &ApiError) {
        let text = gone
            .filter(|_| error.code() == "not_found")
            .map(str::to_owned)
            .or_else(|| error_text(error));
        if let Some(text) = text {
            self.error_of(format!("{failed} {text}"), error);
        }
    }

    /// `notifyError(error)`: the error toast of `error` alone; none for a
    /// lost session.
    pub fn api_error(&mut self, error: &ApiError) {
        if let Some(text) = error_text(error) {
            self.error_of(text, error);
        }
    }

    /// An error toast whose text came from `error`: a server fault's
    /// reference, which the text names, gets a button that copies it.
    fn error_of(&mut self, text: String, error: &ApiError) {
        // The sentence leaves out what the system said; the log keeps it
        // for the diagnostics (GEL-540).
        if error.fault().is_some() {
            tracing::warn!("{text} ({error})");
        }
        let failure = crate::rules::Failure::from_api(error);
        let actions = crate::rules::shown_reference(&failure)
            .map(|reference| {
                (
                    gelabber_i18n::auth::error_copy_reference().to_owned(),
                    Action::Copy(reference.to_owned()),
                )
            })
            .into_iter()
            .collect();
        self.push(text, true, actions);
    }

    fn push(&mut self, text: String, error: bool, actions: Vec<(String, Action)>) {
        // A burst of the same notice shows once; a fourth error is dropped.
        // One with actions is its own.
        if actions.is_empty()
            && self
                .items
                .iter()
                .any(|t| t.text == text && t.error == error && t.actions.is_empty())
        {
            return;
        }
        if error && self.items.iter().filter(|t| t.error).count() >= 3 {
            return;
        }
        self.next += 1;
        self.items.push(Toast {
            id: self.next,
            text,
            error,
            left: if error { ERROR } else { INFO },
            counted: None,
            hover: false,
            focus: false,
            actions,
            text_size: false,
        });
    }

    /// The texts shown now, oldest first.
    pub fn texts(&self) -> Vec<&str> {
        self.items.iter().map(|t| t.text.as_str()).collect()
    }

    /// Counts the running toasts down to `now` and drops the expired ones;
    /// a held toast keeps its time (`hold`/`release`).
    fn advance(&mut self, now: f64) {
        for toast in &mut self.items {
            let since = toast.counted.unwrap_or(now);
            if !toast.held() {
                toast.left -= now - since;
            }
            toast.counted = Some(now);
        }
        self.items.retain(|t| t.held() || t.left > 0.0);
    }

    /// Sets what holds toast `id`; a release leaves it at least 1.5s.
    fn hold(&mut self, id: u64, hover: bool, focus: bool) {
        if let Some(toast) = self.items.iter_mut().find(|t| t.id == id) {
            let was = toast.held();
            toast.hover = hover;
            toast.focus = focus;
            if was && !toast.held() {
                toast.left = toast.left.max(RELEASE_MIN);
            }
        }
    }

    /// Shows the toasts among the notices. Returns the action pressed this
    /// frame that the app carries out.
    pub fn show(&mut self, ui: &Ui) -> Option<Acted> {
        let ctx = ui.ctx().clone();
        self.advance(ctx.input(|i| i.time));
        let mut closed = None;
        let mut acted = None;
        let mut copy = None;
        let mut holds = Vec::new();
        for toast in &self.items {
            let Some(use_) = shown(ui, toast) else {
                holds.push((toast.id, false, false));
                continue;
            };
            if use_.closed || use_.pressed.is_some() {
                closed = Some(toast.id);
            }
            match use_.pressed {
                Some(Action::Open(href)) => acted = Some(Acted::Open(href)),
                Some(Action::LeaveCall) => acted = Some(Acted::LeaveCall),
                Some(Action::CameraWithoutBackground) => {
                    acted = Some(Acted::CameraWithoutBackground);
                }
                Some(Action::ShowSteps(server)) => acted = Some(Acted::ShowSteps(server)),
                Some(Action::Undo(undo)) => acted = Some(Acted::Undo(undo)),
                Some(Action::Copy(reference)) => copy = Some((reference, toast.text.clone())),
                Some(Action::OpenFile(path)) => crate::platform::open_file(&ctx, &path),
                Some(Action::ShowFile(path)) => crate::platform::show_in_folder(&ctx, &path),
                None => {}
            }
            holds.push((toast.id, use_.hover, use_.focus));
        }
        for (id, hover, focus) in holds {
            self.hold(id, hover, focus);
        }
        if let Some(id) = closed {
            self.items.retain(|t| t.id != id);
        }
        // `copyReference`: "Kopiert" says it worked; if it did not, the
        // error comes back to be read off.
        if let Some((reference, text)) = copy {
            if crate::screens::chat::clipboard::copy(&ctx, &reference) {
                self.notify(gelabber_i18n::common::copied());
            } else {
                self.error(text);
            }
        }
        if let Some(next) = self
            .items
            .iter()
            .filter(|t| !t.held())
            .map(|t| t.left)
            .reduce(f64::min)
        {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next.max(0.0)));
        }
        acted
    }
}

/// What was done with a toast in this pass.
struct Used {
    closed: bool,
    pressed: Option<Action>,
    hover: bool,
    focus: bool,
}

/// A toast's card: its words with the close button, and its buttons beside
/// them or, where that leaves the words too narrow, under them.
fn shown(ui: &Ui, toast: &Toast) -> Option<Used> {
    crate::theme::on_page(ui.ctx(), || draw(ui, toast))
}

fn draw(ui: &Ui, toast: &Toast) -> Option<Used> {
    let ctx = ui.ctx();
    let c = Theme::of(ctx).c;
    let mark = if toast.error {
        icons::MD + space::S2
    } else {
        0.0
    };
    let close = control::XS;
    let full = notices::width(ctx) - 2.0 * PAD - mark - close - space::S1;
    let widths: Vec<f32> = toast
        .actions
        .iter()
        .map(|(label, _)| action_button(label).natural_width(ui))
        .collect();
    let row_w = widths.iter().map(|w| w + space::S1).sum::<f32>();
    let below = full - row_w < TEXT_MIN && !widths.is_empty();
    let text_w = if below { full } else { full - row_w };
    let block = Block::wrapped(ui, &toast.text, text::BODY, c.text, text_w);
    let line = text::BODY.line_px();
    let row = if below {
        space::S1 + control::FLOAT
    } else {
        0.0
    };
    let height = 2.0 * PAD + block.height() + row;
    let rank = if toast.error {
        Rank::Urgent
    } else {
        Rank::Passing
    };
    notices::card(ctx, ("toast", toast.id), rank, height, |ui, rect| {
        notices::ground(ui, rect);
        let inner = rect.shrink(PAD);
        // The first line's middle: the mark and the buttons stand there.
        let middle = inner.top() + line / 2.0;
        if toast.error {
            let at = pos2(inner.left(), middle - icons::MD / 2.0);
            icons::paint(ui.painter(), Icon::Warning, at, icons::MD, c.danger);
        }
        block.paint(ui.painter(), pos2(inner.left() + mark, inner.top()));
        // role="status": the message is read out (and found by tests).
        let id = Id::unique(("gelabber-toast", toast.id));
        let card = ui.interact(rect, id, egui::Sense::hover());
        card.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &toast.text));
        // A live node: screen readers announce it as it comes (GEL-126),
        // politely, an error at once.
        let live = if toast.error {
            egui::accesskit::Live::Assertive
        } else {
            egui::accesskit::Live::Polite
        };
        ui.ctx()
            .accesskit_node_builder(card.id, |node| node.set_live(live));
        let at = Rect::from_center_size(
            pos2(inner.right() + space::S1 - close / 2.0, middle),
            Vec2::splat(close),
        );
        let look = IconButton::new(Icon::Close, gelabber_i18n::common::close());
        let button = ui.add(look.size(close).icon_size(icons::SM).at(at));
        let mut used = Used {
            closed: button.clicked(),
            pressed: None,
            hover: button.hovered(),
            focus: button.has_focus(),
        };
        let mut at = if below {
            // The first label starts where the words do.
            let left = inner.left() + mark - space::S3;
            pos2(left, inner.bottom() - control::FLOAT)
        } else {
            pos2(at.left() - row_w, middle - control::FLOAT / 2.0)
        };
        for ((label, action), w) in toast.actions.iter().zip(&widths) {
            let slot = Rect::from_min_size(at, vec2(*w, control::FLOAT));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot));
            let pressed = child.add(action_button(label).width(*w));
            if pressed.clicked() {
                used.pressed = Some(action.clone());
            }
            used.hover |= pressed.hovered();
            used.focus |= pressed.has_focus();
            at.x += w + space::S1;
        }
        // The buttons cover part of the card: any of them holds it.
        used.hover |= card.contains_pointer();
        used
    })
}

fn action_button(label: &str) -> Button<'_> {
    Button::new(label).ghost().small()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(code: &str, fields: serde_json::Value) -> ApiError {
        ApiError::Api {
            status: 400,
            code: code.into(),
            message: String::new(),
            fields,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        }
    }

    #[test]
    fn a_held_toast_keeps_its_time() {
        let mut t = Toasts::default();
        t.notify("Hallo");
        t.advance(0.0);
        t.advance(3.0);
        let id = t.items[0].id;
        // The pointer comes at 3s: the countdown stops.
        t.hold(id, true, false);
        t.advance(30.0);
        assert_eq!(t.texts(), ["Hallo"]);
        // Focus takes over from the pointer: still held.
        t.hold(id, false, true);
        t.advance(60.0);
        assert_eq!(t.texts(), ["Hallo"]);
        // Released: the one second left becomes 1.5s, then it goes.
        t.hold(id, false, false);
        t.advance(61.4);
        assert_eq!(t.texts(), ["Hallo"]);
        t.advance(61.6);
        assert!(t.texts().is_empty());
    }

    #[test]
    fn a_released_toast_runs_out_from_where_it_stopped() {
        let mut t = Toasts::default();
        t.error("Fehler");
        t.advance(0.0);
        t.advance(2.0);
        let id = t.items[0].id;
        t.hold(id, true, false);
        t.advance(100.0);
        t.hold(id, false, false);
        // Eight of the ten seconds are left after the hold.
        t.advance(107.9);
        assert_eq!(t.texts(), ["Fehler"]);
        t.advance(108.1);
        assert!(t.texts().is_empty());
    }

    /// The pointer on the card holds it on screen; once it leaves, the
    /// toast runs out.
    #[test]
    fn the_pointer_holds_a_drawn_toast() {
        use egui_kittest::kittest::Queryable as _;
        let toasts = std::cell::RefCell::new(Toasts::default());
        toasts
            .borrow_mut()
            .notify("Server nicht gefunden oder kein Zugriff.");
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .with_step_dt(0.1)
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                toasts.borrow_mut().show(ui);
            });
        harness.run_steps(5);
        let close = harness.get_by_label("Schließen").rect().center();
        harness.hover_at(close);
        harness.run_steps(100);
        assert_eq!(toasts.borrow().texts().len(), 1, "held for 10s");
        // Held after half a second: 3.5 of the 4 seconds are left.
        harness.hover_at(egui::pos2(1.0, 1.0));
        harness.run_steps(30);
        assert_eq!(toasts.borrow().texts().len(), 1, "runs on where it stopped");
        harness.run_steps(10);
        assert!(toasts.borrow().texts().is_empty());
    }

    /// `notify(…, {action})`: the action's button closes the toast and
    /// hands its address to the app; a toast with an action is its own.
    #[test]
    fn an_action_opens_its_page_and_closes_the_toast() {
        use egui_kittest::kittest::Queryable as _;
        let toasts = std::cell::RefCell::new(Toasts::default());
        let opened = std::cell::RefCell::new(None);
        toasts.borrow_mut().notify("Danke!");
        toasts
            .borrow_mut()
            .notify_action("Danke!", "Ansehen", "/settings/feedback");
        assert_eq!(toasts.borrow().texts(), ["Danke!", "Danke!"]);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .with_step_dt(0.1)
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                if let Some(Acted::Open(href)) = toasts.borrow_mut().show(ui) {
                    *opened.borrow_mut() = Some(href);
                }
            });
        harness.run_steps(2);
        harness.get_by_label("Ansehen").click();
        harness.run_steps(2);
        assert_eq!(opened.borrow().as_deref(), Some("/settings/feedback"));
        assert_eq!(toasts.borrow().texts(), ["Danke!"]);
    }

    /// The toasts of `ctx`'s queued notices, drawn.
    fn queued(toasts: &std::cell::RefCell<Toasts>) -> egui_kittest::Harness<'_> {
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .with_step_dt(0.1)
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                let mut toasts = toasts.borrow_mut();
                toasts.take_queued(ui.ctx());
                toasts.show(ui);
            })
    }

    /// GEL-267: a saved document's toast opens it and shows it in its
    /// folder; each button closes the toast.
    #[test]
    fn a_saved_file_opens_or_shows_its_folder() {
        use crate::platform::files::{Notice, notice};
        use egui_kittest::kittest::Queryable as _;
        let opened = crate::platform::open_testing::Recording::start();
        let toasts = std::cell::RefCell::new(Toasts::default());
        let mut harness = queued(&toasts);
        let path = crate::platform::open_testing::lena("Downloads/bericht.pdf");
        let shown = path.display().to_string();
        notice(&harness.ctx, Notice::Saved(path.clone()));
        harness.run_steps(2);
        harness.get_by_label(&format!("Gespeichert unter {shown}."));
        harness.get_by_label("Öffnen").click();
        harness.run_steps(2);
        assert_eq!(opened.opened(), std::slice::from_ref(&shown));
        assert!(toasts.borrow().texts().is_empty());
        notice(&harness.ctx, Notice::Saved(path));
        harness.run_steps(2);
        harness.get_by_label("Ordner öffnen").click();
        harness.run_steps(2);
        assert_eq!(opened.opened(), [shown.clone(), format!("show {shown}")]);
        assert!(toasts.borrow().texts().is_empty());
    }

    /// A saved program, script or launcher is not opened from its toast:
    /// only its folder is offered. The toast stays as long as an error.
    #[test]
    fn a_saved_program_only_shows_its_folder() {
        use crate::platform::files::{Notice, notice};
        use egui_kittest::kittest::Queryable as _;
        let toasts = std::cell::RefCell::new(Toasts::default());
        let mut harness = queued(&toasts);
        for name in ["setup.exe", "install.sh", "spiel.desktop"] {
            let path = crate::platform::open_testing::lena("Downloads").join(name);
            notice(&harness.ctx, Notice::Saved(path));
        }
        harness.run_steps(2);
        assert_eq!(toasts.borrow().texts().len(), 3);
        assert_eq!(harness.query_all_by_label("Ordner öffnen").count(), 3);
        assert!(harness.query_by_label("Öffnen").is_none());
        harness.run_steps(60);
        assert_eq!(toasts.borrow().texts().len(), 3, "still there after 6 s");
        harness.run_steps(50);
        assert!(toasts.borrow().texts().is_empty());
    }

    /// GEL-195: a menu change's "Rückgängig" closes its toast and hands
    /// the setting from before the change to the app.
    #[test]
    fn undo_hands_back_the_setting_before() {
        use egui_kittest::kittest::Queryable as _;
        let before = Undo::Notifications(gelabber_client::NotificationSetting {
            scope: gelabber_client::SettingScope::Channel,
            id: uuid::Uuid::from_u128(2),
            level: Some(gelabber_client::NotificationLevel::Mentions),
            muted: true,
            muted_until: None,
            voice: false,
            live: None,
            suppress_everyone: false,
        });
        let toasts = std::cell::RefCell::new(Toasts::default());
        let acted = std::cell::RefCell::new(None);
        toasts
            .borrow_mut()
            .undoable("Benachrichtigungen für #spiele: Nichts", before.clone());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .with_step_dt(0.1)
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                if let Some(a) = toasts.borrow_mut().show(ui) {
                    *acted.borrow_mut() = Some(a);
                }
            });
        harness.run_steps(2);
        harness.get_by_label("Rückgängig").click();
        harness.run_steps(2);
        assert_eq!(*acted.borrow(), Some(Acted::Undo(before)));
        assert!(toasts.borrow().texts().is_empty());
    }

    #[test]
    fn duplicates_and_a_fourth_error_are_dropped() {
        let mut t = Toasts::default();
        t.error("a");
        t.error("a");
        t.error("b");
        t.error("c");
        t.error("d");
        t.notify("a");
        assert_eq!(t.texts(), ["a", "b", "c", "a"]);
    }

    /// The 21st different reaction (`{"emoji": "limit"}`, GEL-539) says
    /// the limit, as the web does.
    #[test]
    fn a_reaction_over_the_limit_says_the_limit() {
        let limit = || api("validation_failed", serde_json::json!({"emoji": "limit"}));
        let failed = || gelabber_client::store::failure_text("react:1").unwrap();
        let mut t = Toasts::default();
        let german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        t.failure(failed(), None, &limit());
        drop(german);
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        t.failure(failed(), None, &limit());
        assert_eq!(
            t.texts(),
            [
                "Reaktion nicht gespeichert. Eine Nachricht kann höchstens 20 verschiedene Reaktionen haben.",
                "Reaction not saved. A message can have at most 20 different reactions.",
            ]
        );
    }

    #[test]
    fn a_missing_message_is_named() {
        let mut t = Toasts::default();
        let gone = gelabber_client::store::gone_text("react:1");
        t.failure(
            "Reaktion nicht gespeichert.",
            gone,
            &api("not_found", serde_json::Value::Null),
        );
        // Another error keeps its own text.
        t.failure(
            "Reaktion nicht gespeichert.",
            gone,
            &api("forbidden", serde_json::Value::Null),
        );
        t.failure(
            "Nachricht nicht gelöscht.",
            None,
            &api("not_found", serde_json::Value::Null),
        );
        assert_eq!(
            t.texts(),
            [
                "Reaktion nicht gespeichert. Die Nachricht gibt es nicht mehr.",
                "Reaktion nicht gespeichert. Dafür fehlt dir die Berechtigung.",
                "Nachricht nicht gelöscht. Das gibt es nicht (mehr).",
            ]
        );
    }

    #[test]
    fn error_texts_follow_the_web() {
        assert_eq!(
            error_text(&api("forbidden", serde_json::Value::Null)).as_deref(),
            Some("Dafür fehlt dir die Berechtigung.")
        );
        assert_eq!(
            error_text(&api("unauthenticated", serde_json::Value::Null)),
            None
        );
        assert_eq!(
            error_text(&api(
                "validation_failed",
                serde_json::json!({"name": "required"})
            ))
            .as_deref(),
            Some("Name: Angabe fehlt.")
        );
    }

    /// A request without an answer: a plain sentence by its fault, and
    /// what the system said only in the detail (GEL-540).
    #[test]
    fn network_errors_are_plain_sentences() {
        use gelabber_client::NetworkFault;
        let raw = "Connection refused (os error 111)";
        let cases = [
            (
                NetworkFault::Unreachable,
                "Server nicht erreichbar. Prüfe deine Verbindung.",
            ),
            (NetworkFault::TimedOut, "Gelabber antwortet nicht."),
            (NetworkFault::Tls, "Keine sichere Verbindung zum Server."),
            (
                NetworkFault::Interrupted,
                "Verbindung abgebrochen. Versuche es noch einmal.",
            ),
        ];
        for (fault, sentence) in cases {
            let error = ApiError::network(fault, raw);
            assert_eq!(error_text(&error).as_deref(), Some(sentence));
            assert_eq!(error.detail(), Some(raw));
        }
        let mut toasts = Toasts::default();
        toasts.failure(
            "Nachricht nicht gelöscht.",
            None,
            &ApiError::network(NetworkFault::Unreachable, raw),
        );
        let text = &toasts.items[0].text;
        assert_eq!(
            text,
            "Nachricht nicht gelöscht. Server nicht erreichbar. Prüfe deine Verbindung."
        );
        assert!(!text.contains("os error"), "{text}");
    }

    /// The detail a toast leaves out goes to the log, at the level it
    /// keeps by default.
    #[test]
    fn a_network_toast_logs_its_detail() {
        use std::sync::{Arc, Mutex};
        #[derive(Clone, Default)]
        struct Lines(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Lines {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let lines = Lines::default();
        let writer = lines.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        let error = ApiError::network(
            gelabber_client::NetworkFault::Unreachable,
            "Connection refused (os error 111)",
        );
        tracing::subscriber::with_default(subscriber, || {
            Toasts::default().failure("Nachricht nicht gelöscht.", None, &error);
        });
        let log = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        assert!(log.contains("WARN"), "{log}");
        assert!(log.contains("Connection refused (os error 111)"), "{log}");
    }

    /// Every optimistic write: its op fails in the store, the notice
    /// becomes the web's toast with the API error appended.
    #[test]
    fn failed_writes_show_their_toast() {
        use egui_kittest::kittest::Queryable as _;
        let cases = [
            ("server_update:1", "Server nicht gespeichert."),
            ("delete_server:1", "Server nicht gelöscht."),
            ("leave:1", "Server nicht verlassen."),
            ("create_category", "Kategorie nicht erstellt."),
            ("category:1", "Kategorie nicht gespeichert."),
            ("delete_category:1", "Kategorie nicht gelöscht."),
            ("create_channel", "Kanal nicht erstellt."),
            ("channel:1", "Kanal nicht gespeichert."),
            ("delete_channel:1", "Kanal nicht gelöscht."),
            ("revoke:abc", "Einladung nicht widerrufen."),
            ("kick:1", "Mitglied nicht entfernt."),
            ("ban:1", "Mitglied nicht gesperrt."),
            ("unban:1", "Mitglied nicht entsperrt."),
            ("edit:1", "Änderung nicht gespeichert."),
            ("delete:1", "Nachricht nicht gelöscht."),
            ("react:1", "Reaktion nicht gespeichert."),
            ("dm", "Unterhaltung nicht geöffnet."),
        ];
        let client = gelabber_client::Client::new("http://127.0.0.1:9").expect("client");
        for (key, failed) in cases {
            client.fail_op(key, api("forbidden", serde_json::Value::Null));
            assert!(
                client
                    .with_state(|s| matches!(s.op(key), Some(gelabber_client::OpState::Failed(_))))
            );
            let toasts = std::cell::RefCell::new(Toasts::default());
            let c = client.clone();
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(800.0, 400.0))
                .build_ui(|ui| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::set(ui.ctx(), Theme::dark());
                    let mut toasts = toasts.borrow_mut();
                    for notice in c.take_notices() {
                        if let gelabber_client::Notice::Failed {
                            failed,
                            gone,
                            error,
                        } = notice
                        {
                            toasts.failure(failed, gone, &error);
                        }
                    }
                    toasts.show(ui);
                });
            harness.run_steps(3);
            let text = format!("{failed} Dafür fehlt dir die Berechtigung.");
            harness.get_by_label(&text);
            drop(harness);
            assert_eq!(toasts.borrow().texts(), [text.as_str()]);
        }
        // A lost session shows no toast: the app goes to the login page.
        client.fail_op("delete:2", api("unauthenticated", serde_json::Value::Null));
        let mut t = Toasts::default();
        for notice in client.take_notices() {
            if let gelabber_client::Notice::Failed {
                failed,
                gone,
                error,
            } = notice
            {
                t.failure(failed, gone, &error);
            }
        }
        assert!(t.texts().is_empty());
    }

    thread_local! {
        static COPIED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn record(_: &egui::Context, text: &str) -> bool {
        COPIED.with(|c| c.borrow_mut().push(text.to_owned()));
        true
    }

    fn fault(status: u16, code: &str) -> ApiError {
        ApiError::Api {
            status,
            code: code.into(),
            message: String::new(),
            fields: serde_json::Value::Null,
            retry_after: None,
            request_id: Some(Box::new("9f2c41d07ab3e815".into())),
            scope: None,
            limit: None,
            measure: None,
        }
    }

    /// `notifyError` (toasts.test.ts, GEL-216): a server fault's toast
    /// names its reference and copies it; the toast closes, "Kopiert" says
    /// it worked. A fault with a sentence of its own has no button.
    #[test]
    fn a_server_faults_toast_copies_its_reference() {
        use egui_kittest::kittest::Queryable as _;
        let toasts = std::cell::RefCell::new(Toasts::default());
        toasts
            .borrow_mut()
            .failure("Nachricht nicht gelöscht.", None, &fault(500, "internal"));
        toasts.borrow_mut().failure(
            "GIF nicht gesendet.",
            None,
            &fault(502, "upstream_unavailable"),
        );
        let gateway = format!(
            "GIF nicht gesendet. {}",
            gelabber_i18n::auth::error_upstream_unavailable()
        );
        assert_eq!(
            toasts.borrow().texts(),
            [
                "Nachricht nicht gelöscht. Da ist etwas schiefgelaufen. Referenz: 9f2c41d07ab3e815",
                gateway.as_str(),
            ]
        );
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 720.0))
            .with_step_dt(0.1)
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                crate::screens::chat::clipboard::set_copier(ui.ctx(), record);
                assert_eq!(toasts.borrow_mut().show(ui), None);
            });
        harness.run_steps(2);
        assert_eq!(harness.query_all_by_label("Referenz kopieren").count(), 1);
        harness.get_by_label("Referenz kopieren").click();
        harness.run_steps(2);
        assert_eq!(COPIED.with(|c| c.borrow().clone()), ["9f2c41d07ab3e815"]);
        assert_eq!(toasts.borrow().texts(), [gateway.as_str(), "Kopiert"]);
        // The other ways to an error toast carry it too.
        let mut t = Toasts::default();
        t.api_error(&fault(500, "internal"));
        assert_eq!(
            t.texts(),
            ["Da ist etwas schiefgelaufen. Referenz: 9f2c41d07ab3e815"]
        );
        assert!(
            matches!(&t.items[0].actions[..], [(_, Action::Copy(id))] if id == "9f2c41d07ab3e815")
        );
        t.api_error(&fault(401, "unauthenticated"));
        assert_eq!(t.texts().len(), 1);
    }

    /// Where the clipboard fails, the error comes back to be read off.
    #[test]
    fn a_reference_that_could_not_be_copied_comes_back() {
        use egui_kittest::kittest::Queryable as _;
        let toasts = std::cell::RefCell::new(Toasts::default());
        toasts.borrow_mut().api_error(&fault(500, "internal"));
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .with_step_dt(0.1)
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                crate::screens::chat::clipboard::set_copier(ui.ctx(), |_, _| false);
                toasts.borrow_mut().show(ui);
            });
        harness.run_steps(2);
        harness.get_by_label("Referenz kopieren").click();
        harness.run_steps(2);
        assert_eq!(
            toasts.borrow().texts(),
            ["Da ist etwas schiefgelaufen. Referenz: 9f2c41d07ab3e815"]
        );
    }
}
