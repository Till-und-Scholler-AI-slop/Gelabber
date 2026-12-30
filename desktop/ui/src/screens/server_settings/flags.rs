//! Server settings "Gemeldete Nachrichten" (GEL-136): the open flags of
//! messages for the server's flag moderators, oldest first, each with what
//! the reporter saw, the way to the message, "Erledigt" and, with
//! `manage_messages`, "Nachricht löschen". The count follows `fl`
//! (`State::flags`).

use egui::{Sense, Ui, vec2};
use gelabber_client::{ApiError, Flag, FlagList, Permission, Role, ServerDetail};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::Load;
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message};
use crate::screens::chat::mentions;
use crate::screens::settings::controls::{self, Status};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Button, InlineStatus};

/// What a row's button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Done,
    /// The message goes (the chat's delete route), then the flag is done.
    Delete,
}

/// "Erledigt" or "Nachricht löschen" on its way.
type Answer = Pending<Result<(), ApiError>>;

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Flags {
    list: Option<Result<FlagList, ApiError>>,
    load: Load<FlagList>,
    /// The `fl` changes last seen for this server.
    seen: Option<u64>,
    /// The open flags: from the list just read, or the last `fl`.
    count: Option<i64>,
    /// An answer on its way: which flag, and what was asked.
    answer: Option<(Uuid, Act, Answer)>,
    /// "Nachricht löschen" asks first: the flag and its message.
    asking: Option<(Uuid, Uuid)>,
    status: Status,
    /// When the section opened: "vor 2 Stunden" needs no live clock.
    opened_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl Flags {
    /// Whether the reports were read, or could not be.
    pub(super) fn answered(&self) -> bool {
        self.list.is_some()
    }

    /// The open flags for the page's badge, when there are any.
    pub(super) fn open(&self) -> Option<u64> {
        self.count.filter(|n| *n > 0).map(|n| n as u64)
    }
}

/// Whether the caller may delete someone else's message here.
fn deletes(detail: &ServerDetail) -> bool {
    detail.server.role == Role::Owner || detail.server.can(Permission::ManageMessages)
}

fn confirm_key(flag: Uuid) -> String {
    format!("flag-delete:{flag}")
}

/// Sends "Erledigt", or deletes the message first: a message already gone
/// (`404`) counts as deleted.
fn answer(app: &AppCtx, f: &mut Flags, flag: Uuid, message: Uuid, act: Act) {
    f.status.clear();
    let http = app.client.http().clone();
    let pending = Pending::spawn(app.client, async move {
        if act == Act::Delete {
            match http.delete_message(message).await {
                Err(e) if e.status() != Some(404) => return Err(e),
                _ => {}
            }
        }
        http.flag_done(flag).await
    });
    f.answer = Some((flag, act, pending));
}

fn reload(app: &AppCtx, f: &mut Flags, server: Uuid) {
    let http = app.client.http().clone();
    f.load = Some(Pending::spawn(app.client, async move {
        http.flags(server).await
    }));
}

/// Loads the list and takes the answers while the section is `shown`.
pub(super) fn poll_loads(ui: &Ui, app: &mut AppCtx, f: &mut Flags, server: Uuid, shown: bool) {
    if !shown {
        return;
    }
    if f.opened_at.is_none() {
        f.opened_at = Some(chrono::Utc::now());
    }
    if f.list.is_none() && f.load.is_none() {
        reload(app, f, server);
    }
    // `fl`: the count changed, so the list reads itself again.
    let frame = app.client.with_state(|s| s.flags.get(&server).copied());
    if let Some(frame) = frame
        && f.seen != Some(frame.changes)
    {
        let first = f.seen.is_none();
        f.seen = Some(frame.changes);
        f.count = Some(frame.pending);
        if !first || f.list.is_some() {
            reload(app, f, server);
        }
    }
    if let Some(result) = poll(&mut f.load) {
        if let Ok(list) = &result {
            f.count = Some(list.total);
            app.client.note_flag_count(server, list.total);
        }
        f.list = Some(result);
    }
    let answered = f
        .answer
        .as_mut()
        .and_then(|(flag, _, pending)| pending.take().map(|result| (*flag, result)));
    if let Some((flag, result)) = answered {
        f.answer = None;
        match result {
            // Off the list at once; the count follows `fl`.
            Ok(()) => {
                if let Some(Ok(list)) = &mut f.list {
                    list.flags.retain(|x| x.id != flag);
                }
            }
            Err(e) => f.status.error(
                ui,
                failure_message(&Failure::from_api(&e), chrono::Utc::now()),
            ),
        }
        reload(app, f, server);
    }
    // "Nachricht löschen", confirmed as the chat's delete of someone
    // else's message.
    if let Some((flag, message)) = f.asking
        && let Some(yes) = controls::answer(ui.ctx(), &confirm_key(flag))
    {
        f.asking = None;
        if yes {
            answer(app, f, flag, message, Act::Delete);
        }
    }
    if f.load.is_some() || f.answer.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// The section's body under its heading: the status line, then the rows.
pub(super) fn section(ui: &mut Ui, app: &mut AppCtx, f: &mut Flags, detail: &ServerDetail) {
    let server = detail.server.id;
    super::part(ui, texts::section_flags());
    if let Some((m, t)) = f.status.current(ui) {
        ui.add(InlineStatus::new(Some(&m), t));
        ui.add_space(10.0);
    }
    let list = match &f.list {
        None => {
            controls::hint(ui, texts::flags_loading());
            return;
        }
        Some(Err(_)) => {
            let pending = f.load.is_some();
            if crate::widgets::load_error(ui, texts::flags_load_failed(), pending) && !pending {
                reload(app, f, server);
            }
            return;
        }
        Some(Ok(list)) if list.flags.is_empty() => {
            controls::hint(ui, texts::flags_empty());
            return;
        }
        Some(Ok(list)) => list.flags.clone(),
    };
    let now = f.opened_at.unwrap_or_else(chrono::Utc::now);
    let busy = f.answer.as_ref().map(|(flag, act, _)| (*flag, *act));
    let deletes = deletes(detail);
    for (i, flag) in list.iter().enumerate() {
        if i > 0 {
            ui.add_space(space::S3);
        }
        match row(ui, app, server, flag, now, busy, deletes) {
            Some(Act::Done) => answer(app, f, flag.id, flag.message_id, Act::Done),
            Some(Act::Delete) => {
                f.asking = Some((flag.id, flag.message_id));
                controls::ask(
                    ui.ctx(),
                    controls::Confirm::danger(
                        &confirm_key(flag.id),
                        gelabber_i18n::chat::delete_title_other(&flag.snapshot.author.name),
                        Some(gelabber_i18n::chat::delete_message()),
                        gelabber_i18n::common::delete(),
                    ),
                );
            }
            None => {}
        }
    }
}

/// One flag in a box: "Spam: Gemeldet von Kai", when, the details, what the
/// reporter saw ("Jonas, #allgemein", or "Jonas, hilfe › Wer kommt?" from a
/// post, over the text and its files), then the buttons. The button pressed, if one was.
fn row(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    flag: &Flag,
    now: chrono::DateTime<chrono::Utc>,
    busy: Option<(Uuid, Act)>,
    deletes: bool,
) -> Option<Act> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let inner = (width - 2.0 * space::S4).max(40.0);
    let frame = egui::Frame::new()
        .fill(c.panel)
        .corner_radius(corner(theme.radius.sm))
        .inner_margin(space::S4);
    let mut picked = None;
    frame.show(ui, |ui| {
        ui.set_width(inner);
        ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
        let at = flag.created_at.min(now);
        let when = crate::screens::chat::time::format_from_now(at, now);
        let reason = crate::screens::shell::overlays::report::reason_label(flag.reason);
        let by = match &flag.reporter {
            Some(reporter) => texts::flags_by(&reporter.name),
            None => texts::flags_by_unnamed().to_owned(),
        };
        paragraph(
            ui,
            &format!("{reason}: {by}"),
            text::UI.weight(600.0),
            c.text,
            inner,
        );
        paragraph(ui, &when, text::META, c.muted, inner);
        if !flag.details.is_empty() {
            paragraph(ui, &flag.details, text::BODY, c.text, inner);
        }
        // What the reporter saw.
        let snapshot = &flag.snapshot;
        let author = &snapshot.author.name;
        let place = match (&snapshot.channel.forum_name, &snapshot.channel.name) {
            (Some(forum), title) => {
                let title = title.as_deref().unwrap_or_default();
                format!("{author}, {}", gelabber_i18n::forums::place(forum, title))
            }
            (None, Some(channel)) => format!("{author}, #{channel}"),
            (None, None) => author.clone(),
        };
        let quote = egui::Frame::new()
            .fill(c.surface)
            .corner_radius(corner(theme.radius.sm))
            .inner_margin(space::S3);
        quote.show(ui, |ui| {
            let w = (inner - 2.0 * space::S3).max(40.0);
            ui.set_width(w);
            paragraph(ui, &place, text::UI.weight(600.0), c.text, w);
            if !snapshot.content.is_empty() {
                let content = app.client.with_state(|s| {
                    let names = s.detail(server).map(mentions::server_names);
                    let channels = mentions::known_channels(s);
                    mentions::readable(&snapshot.content, &names.unwrap_or_default(), &channels)
                });
                paragraph(ui, &content, text::BODY, c.text, w);
            }
            for file in &snapshot.attachments {
                paragraph(ui, file, text::META, c.muted, w);
            }
        });
        ui.horizontal(|ui| {
            let pending = |act: Act| busy == Some((flag.id, act));
            if flag.message_exists {
                let go = Button::new(texts::flags_go()).small().ghost();
                if ui.add(go).clicked() {
                    crate::screens::shell::overview::open_message(
                        ui,
                        app,
                        server,
                        flag.channel_id,
                        flag.message_id,
                    );
                }
            } else {
                let gone = Block::single(ui, texts::flags_deleted(), text::META, c.muted);
                let (rect, response) = ui.allocate_exact_size(
                    vec2(gone.width(), crate::theme::control::SM),
                    Sense::hover(),
                );
                gone.paint(
                    ui.painter(),
                    egui::pos2(rect.left(), rect.center().y - gone.height() / 2.0),
                );
                crate::widgets::announce(&response, egui::Role::Label, texts::flags_deleted());
            }
            let done = Button::new(texts::flags_done())
                .small()
                .primary()
                .disabled(busy.is_some())
                .pending(pending(Act::Done).then_some(texts::flags_done()));
            if ui.add(done).clicked() {
                picked = Some(Act::Done);
            }
            if deletes && flag.message_exists {
                let delete = Button::new(texts::flags_delete())
                    .small()
                    .disabled(busy.is_some())
                    .pending(pending(Act::Delete).then_some(texts::flags_delete()));
                if ui.add(delete).clicked() {
                    picked = Some(Act::Delete);
                }
            }
        });
    });
    picked
}

/// A wrapped paragraph that screen readers read.
fn paragraph(ui: &mut Ui, s: &str, style: text::TextStyle, color: egui::Color32, width: f32) {
    let block = Block::wrapped(ui, s, style, color, width);
    let (rect, response) = ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
    block.paint(ui.painter(), rect.min);
    crate::widgets::announce(&response, egui::Role::Label, s);
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, Reply, click_role, launcher, lena, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const FLAG: &str = "00000000-0000-4000-8000-0000000000f1";
    const MESSAGE: &str = "00000000-0000-4000-8000-0000000000f2";

    /// Kai's flag of a message Jonas wrote in `channel`.
    fn flagged(channel: serde_json::Value, created_at: &str) -> serde_json::Value {
        json!({
            "id": FLAG, "message_id": MESSAGE, "channel_id": channel["id"],
            "reporter": {"id": "00000000-0000-4000-8000-000000000044", "name": "Kai"},
            "reason": "spam", "details": "Schon wieder.",
            "created_at": created_at, "message_exists": true,
            "snapshot": {
                "message_id": MESSAGE,
                "author": {"id": "00000000-0000-4000-8000-00000000007c",
                           "name": "Jonas", "avatar_url": null},
                "content": "Kauft billige Uhren!", "attachments": [],
                "created_at": "2026-11-11T09:00:00Z", "edited_at": null,
                "server": {"id": HOME, "name": "Wohnzimmer"},
                "channel": channel
            }
        })
    }

    /// The owner of Wohnzimmer opens "Offen": Kai's flag
    /// shows who flagged it and what Jonas wrote. "Nachricht löschen" asks
    /// as the chat does, then deletes the message through the chat's route
    /// and marks the flag done; the flag leaves the list.
    #[test]
    fn a_flagged_message_is_deleted_after_asking_and_the_flag_is_done() {
        let _config = TempConfig::new("flags-delete");
        // Two hours ago, for a stable "vor 2 Stunden".
        let flagged_at = (chrono::Utc::now() - chrono::Duration::minutes(125)).to_rfc3339();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf",
                "operator": false, "server_version": env!("CARGO_PKG_VERSION")
            }))),
            ("GET", p) if p == format!("/servers/{HOME}/flags") => Some(Reply::json(json!({
                "total": 1,
                "flags": [flagged(json!({"id": ALLGEMEIN, "name": "allgemein"}), &flagged_at)]
            }))),
            ("DELETE", p) if p == format!("/messages/{MESSAGE}") => {
                Some(Reply::status(204, serde_json::Value::Null))
            }
            ("POST", p) if p == format!("/flags/{FLAG}/done") => {
                Some(Reply::status(204, serde_json::Value::Null))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &super::super::testing::at("offen"));
        wait_for_label(&mut harness, "Kauft billige Uhren!");
        wait_until_idle(&mut harness);
        harness.get_by_label("Schon wieder.");
        harness.get_by_label("Spam: Gemeldet von Kai");
        harness.get_by_label("vor 2 Stunden");
        harness.get_by_label("Jonas, #allgemein");
        click_role(&mut harness, A11y::Button, "Nachricht löschen");
        wait_for_label(&mut harness, "Nachricht von Jonas löschen?");
        assert!(!api.saw(&format!("DELETE /messages/{MESSAGE}")));
        click_role(&mut harness, A11y::Button, "Löschen");
        let done = format!("POST /flags/{FLAG}/done");
        wait_for(&mut harness, "the flag to be done", |_| api.saw(&done));
        assert!(api.saw(&format!("DELETE /messages/{MESSAGE}")));
        wait_for(&mut harness, "the flag to leave", |h| {
            h.query_by_label("Schon wieder.").is_none()
        });
    }

    /// A message from a post says which forum and post it is from (GEL-755);
    /// a picture's post has no title (GEL-276).
    #[test]
    fn a_flag_from_a_post_names_the_forum_and_the_post() {
        let _config = TempConfig::new("flags-post");
        let post = "00000000-0000-4000-8000-0000000000f3";
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf",
                "operator": false, "server_version": env!("CARGO_PKG_VERSION")
            }))),
            ("GET", p) if p == format!("/servers/{HOME}/flags") => {
                let from = |id: &str, title: &str, forum: &str| {
                    let channel = json!({"id": post, "name": title, "forum_name": forum});
                    let mut flag = flagged(channel, "2026-11-11T09:05:00Z");
                    flag["id"] = json!(id);
                    flag
                };
                Some(Reply::json(json!({
                    "total": 2,
                    "flags": [
                        from(FLAG, "Wer kommt?", "hilfe"),
                        from("00000000-0000-4000-8000-0000000000f4", "", "fotos"),
                    ]
                })))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &super::super::testing::at("offen"));
        wait_for(&mut harness, "both flags", |h| {
            h.query_all_by_label("Kauft billige Uhren!").count() == 2
        });
        harness.get_by_label("Jonas, hilfe › Wer kommt?");
        harness.get_by_label("Jonas, fotos");
    }
}
