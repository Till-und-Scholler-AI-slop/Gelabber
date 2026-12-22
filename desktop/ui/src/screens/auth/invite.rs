//! `/invite/{code}` (pages/InvitePage.tsx): the server an invite opens,
//! and one click to join it, or a request where new members need approval
//! (GEL-153); without a session the way to an account and back (GEL-123).

use egui::{Color32, Pos2, Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::{ApiError, InviteApproval, RequestAnswer, RequestState};
use gelabber_i18n::intl::{Unit, format_relative};
use gelabber_i18n::{auth, common, discovery};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Request, form_error, layout, result_lines, submit, submit_after, wide_button};
use crate::app::{AppCtx, SessionStatus, with_query};
use crate::images::ImageState;
use crate::initials::{initials, tile_tone};
use crate::rules::{Failure, error_message, failure_message, format_day, shown_reference};
use crate::screens::discover::request_message::RequestMessage;
use crate::screens::discover::{requests_changed, requests_version};
use crate::task::{Pending, poll};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Button, FormError};

pub struct State {
    code: String,
    /// Whether the rest is what someone signed in sees.
    signed_in: bool,
    preview: Option<Result<Value, Failure>>,
    load: Request,
    join: Request,
    join_failure: Option<Failure>,
    /// The request to join, where the link leads to one.
    message: RequestMessage,
    send: Option<Pending<Result<RequestAnswer, ApiError>>>,
    withdraw: Option<Pending<Result<(), ApiError>>>,
    /// The [`requests_version`] the preview is from.
    requests: u64,
}

impl State {
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            signed_in: false,
            preview: None,
            load: None,
            join: None,
            join_failure: None,
            message: RequestMessage::default(),
            send: None,
            withdraw: None,
            requests: 0,
        }
    }

    /// The account's request as the server just answered, without waiting
    /// for the preview to say so.
    fn requested(&mut self, ctx: &egui::Context, request: Option<RequestState>) {
        if let Some(Ok(preview)) = &mut self.preview {
            preview["approval"]["request"] = json!(request);
        }
        requests_changed(ctx);
    }
}

/// Answers that say the link itself is no good, not that loading failed.
const DEAD: [&str; 4] = ["not_found", "invite_invalid", "banned", "server_blocked"];

fn load(app: &AppCtx, s: &State) -> Request {
    let http = app.client.http().clone();
    let public = if s.signed_in { "" } else { "/public" };
    let path = format!("/invites/{}{public}", s.code);
    Some(Pending::spawn(app.client, async move {
        http.get::<Value>(&path).await
    }))
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let signed_in = matches!(app.session.status, SessionStatus::Authenticated(_));
    if s.signed_in != signed_in {
        *s = State {
            signed_in,
            ..State::new(&s.code)
        };
    }
    let requests = requests_version(ui.ctx());
    if s.load.is_none() && (s.preview.is_none() || s.requests != requests) {
        s.requests = requests;
        s.load = load(app, s);
    }
    if let Some(result) = poll(&mut s.load) {
        // A v0.29 server shows nothing without a session: registration
        // comes first there. remove in v0.31
        if !signed_in && matches!(&result, Err(error) if error.status() == Some(404)) {
            app.nav.replace(&back_here("/register", &s.code));
            return;
        }
        let result = result.map_err(|e| Failure::from_api(&e));
        // A failed refresh leaves what is shown, unless the link is dead.
        let refreshing = matches!(s.preview, Some(Ok(_)));
        if !matches!(&result, Err(f) if refreshing && !DEAD.contains(&f.code.as_str())) {
            s.preview = Some(result);
        }
    }
    if let Some(result) = poll(&mut s.send) {
        match result {
            Ok(answer) => s.requested(ui.ctx(), Some(answer.request)),
            Err(error) => {
                s.message.refused(&error);
                // Declined, let in or banned meanwhile: the preview says so.
                s.load = load(app, s);
            }
        }
    }
    if let Some(result) = poll(&mut s.withdraw) {
        match result {
            Ok(()) => s.requested(ui.ctx(), None),
            Err(error) => {
                app.toasts.api_error(&error);
                s.load = load(app, s);
            }
        }
    }
    if let Some(result) = poll(&mut s.join) {
        match result {
            Ok(server) => {
                if let Some(id) = server.get("id").and_then(Value::as_str) {
                    app.nav.replace(&format!("/s/{id}"));
                    return;
                }
            }
            Err(error) => {
                // The approval was switched on since: the preview has the form.
                if error.code() == "join_request_required" {
                    s.load = load(app, s);
                }
                s.join_failure = Some(Failure::from_api(&error));
            }
        }
    }

    let dead_join = s
        .join_failure
        .as_ref()
        .filter(|f| DEAD.contains(&f.code.as_str()))
        .cloned();
    let dead_load = match &s.preview {
        Some(Err(failure)) if DEAD.contains(&failure.code.as_str()) => Some(failure.clone()),
        _ => None,
    };
    if let Some(failure) = dead_join.or(dead_load).filter(|_| s.preview.is_some()) {
        dead(ui, app, &failure, signed_in);
        return;
    }
    match &s.preview {
        None => skeleton(ui, app),
        Some(Err(failure)) => {
            let message = failure_message(failure, chrono::Utc::now());
            let reloading = s.load.is_some();
            let mut retry = false;
            // A pause of joins (GEL-157) passes: "Erneut versuchen" stays.
            let heading = if failure.code == "joins_paused" {
                auth::invite_joins_paused_title()
            } else {
                auth::invite_load_failed()
            };
            layout::frame(ui, app, "invite-error", |ui, app| {
                layout::heading(ui, heading);
                layout::lead(ui, &message);
                ui.add_space(space::S6);
                retry = ui
                    .add(
                        Button::new(common::try_again())
                            .primary()
                            .large()
                            .fill()
                            .pending(reloading.then_some(common::loading())),
                    )
                    .clicked();
                ui.add_space(space::S2);
                if signed_in {
                    if wide_button(ui, auth::invite_to_servers(), true) {
                        app.nav.navigate("/");
                    }
                } else if wide_button(ui, auth::page_to_sign_in(), true) {
                    app.nav.navigate(&back_here("/login", &s.code));
                }
            });
            if retry && !reloading {
                s.load = load(app, s);
            }
        }
        Some(Ok(preview)) => {
            let preview = preview.clone();
            if signed_in {
                loaded(ui, app, s, &preview);
            } else {
                signed_out(ui, app, &s.code, &preview);
            }
        }
    }
}

/// `page` that leads back to the invite once someone is signed in.
fn back_here(page: &str, code: &str) -> String {
    with_query(page, &[("redirect", &format!("/invite/{code}"))])
}

/// `SignedOutInvite`: the server, then an account or the sign-in.
fn signed_out(ui: &mut Ui, app: &mut AppCtx, code: &str, preview: &Value) {
    layout::frame(ui, app, "invite", |ui, app| {
        invite_server(ui, app, preview);
        let needs_approval = preview["needs_approval"].as_bool().unwrap_or(false);
        if needs_approval {
            ui.add_space(space::S2);
            layout::message_lead(ui, auth::invite_needs_approval());
        }
        ui.add_space(space::S6);
        let register = if needs_approval {
            auth::invite_create_account_to_request()
        } else {
            auth::invite_create_account()
        };
        let register = Button::new(register).primary().large().fill();
        if ui.add(register).clicked() {
            app.nav.navigate(&back_here("/register", code));
        }
        ui.add_space(space::S2);
        if wide_button(ui, auth::invite_sign_in(), false) {
            app.nav.navigate(&back_here("/login", code));
        }
    });
}

fn loaded(ui: &mut Ui, app: &mut AppCtx, s: &mut State, preview: &Value) {
    let server = &preview["server"];
    let id = server["id"].as_str().unwrap_or_default().to_owned();
    let member = preview["member"].as_bool().unwrap_or(false);
    let approval = InviteApproval::deserialize(&preview["approval"]).ok();
    let requested = approval.as_ref().is_some_and(|a| a.request.is_some());
    let pending = s.join.is_some();
    let join_message = s
        .join_failure
        .as_ref()
        .map(|f| failure_message(f, chrono::Utc::now()));
    let mut join = false;
    layout::frame(ui, app, "invite", |ui, app| {
        invite_server(ui, app, preview);
        ui.add_space(space::S6);
        if member {
            if ui
                .add(
                    Button::new(auth::invite_to_server())
                        .primary()
                        .large()
                        .fill(),
                )
                .clicked()
            {
                app.nav.navigate(&format!("/s/{id}"));
            }
        } else if let Some(approval) = &approval {
            request(ui, app, s, &id, approval);
        } else {
            if let Some(message) = join_message {
                let theme = Theme::of(ui.ctx());
                let reference = s.join_failure.as_ref().and_then(shown_reference);
                ui.add(
                    FormError::new(&message)
                        .on(theme.c.panel)
                        .reference(reference),
                );
                ui.add_space(space::S3);
            }
            join = submit(ui, auth::invite_join(), auth::invite_joining(), pending);
        }
        ui.add_space(space::S2);
        let leave = if requested {
            auth::invite_to_servers()
        } else {
            common::cancel()
        };
        if wide_button(ui, leave, true) {
            app.nav.navigate("/");
        }
    });
    if join && !pending {
        s.join_failure = None;
        let http = app.client.http().clone();
        let path = format!("/invites/{}/join", s.code);
        s.join = Some(Pending::spawn(app.client, async move {
            http.send::<Value, Value>(Method::POST, &path, &json!({}))
                .await
        }));
    }
}

/// `JoinRequest`: the message to ask with, or how the request sent before
/// stands.
fn request(ui: &mut Ui, app: &AppCtx, s: &mut State, server: &str, approval: &InviteApproval) {
    match approval.request {
        Some(RequestState::Pending) => {
            layout::message_lead(ui, auth::invite_requested());
            ui.add_space(space::S5);
            let label = discovery::actions_withdraw();
            let withdrawing = s.withdraw.is_some();
            let button = Button::new(label)
                .large()
                .fill()
                .pending(withdrawing.then_some(label));
            if ui.add(button).clicked()
                && !withdrawing
                && let Ok(server) = server.parse()
            {
                let http = app.client.http().clone();
                s.withdraw = Some(Pending::spawn(app.client, async move {
                    http.withdraw_request(server).await
                }));
            }
        }
        Some(RequestState::Declined) => {
            let mut text = discovery::actions_declined().to_owned();
            if let Some(at) = approval.retry_at {
                let again = discovery::actions_declined_until(&format_day(at));
                text = format!("{text}. {again}");
            }
            layout::message_lead(ui, &text);
            ui.add_space(space::S3);
        }
        None => {
            layout::message_lead(ui, auth::invite_needs_approval());
            ui.add_space(space::S2);
            layout::message_lead(ui, discovery::request_moderators());
            ui.add_space(space::S5);
            let required = approval.message_required;
            let prompt = approval.request_prompt.as_deref();
            let entered = s.message.field(ui, prompt, required, false);
            ui.add_space(space::S5);
            form_error(ui, &s.message.errors);
            let sending = s.send.is_some();
            let cooldown = s.message.errors.cooldown();
            let sent = submit_after(
                ui,
                discovery::actions_request(),
                discovery::request_sending(),
                sending,
                cooldown,
            );
            if (sent || entered)
                && !sending
                && cooldown == 0
                && let Some(message) = s.message.checked(required)
            {
                let http = app.client.http().clone();
                let code = s.code.clone();
                s.send = Some(Pending::spawn(app.client, async move {
                    http.request_invite(&code, &message).await
                }));
            }
        }
    }
}

/// `InviteServer`: the banner and the tile on its lower edge, "Einladung
/// zu", the name, the description, members and expiry. A v0.29 server sends
/// neither banner nor description.
fn invite_server(ui: &mut Ui, app: &AppCtx, preview: &Value) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let server = &preview["server"];
    let name = server["name"].as_str().unwrap_or_default();
    // The public preview names no server id: the code picks the tint.
    let tone = server["id"].as_str().or(preview["code"].as_str());
    let member = preview["member"].as_bool().unwrap_or(false);
    let width = ui.available_width();
    let banner = server["banner_url"].as_str();
    let banner = banner.map(|url| app.images.get(ui.ctx(), url));
    let on_banner = if let Some(ImageState::Ready(texture)) = &banner {
        let size = Vec2::new(width, width / 3.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let round = corner(theme.radius.md);
        crate::images::paint_cover(ui.painter(), rect, round, texture);
        ui.add_space(-28.0);
        true
    } else {
        false
    };
    let (tile, _) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::hover());
    let tile = Rect::from_center_size(tile.center(), Vec2::splat(56.0));
    if on_banner {
        ui.painter()
            .rect_filled(tile.expand(4.0), corner(theme.radius.lg + 4.0), c.panel);
    }
    let icon = server["icon_url"]
        .as_str()
        .map(|url| app.images.get(ui.ctx(), url));
    match icon {
        Some(ImageState::Ready(texture)) => {
            ui.painter().add(
                egui::epaint::RectShape::filled(tile, corner(theme.radius.lg), Color32::WHITE)
                    .with_texture(
                        texture.id(),
                        crate::images::cover_uv(texture.resolution_vec2(), tile.size()),
                    ),
            );
        }
        _ => {
            ui.painter().rect_filled(
                tile,
                corner(theme.radius.lg),
                theme.tile(tile_tone(tone.unwrap_or_default())),
            );
            let style = TextStyle::new(20.0, 600.0, 1.0).tracking(0.02);
            let letters = Block::single(ui, &initials(name), style, c.text);
            letters.paint(
                ui.painter(),
                Pos2::new(
                    tile.center().x - letters.width() / 2.0,
                    tile.center().y - letters.height() / 2.0,
                ),
            );
        }
    }
    // margin-bottom 8 on the tile, then the column gap of 8.
    ui.add_space(space::S2 + space::S2);
    centered(
        ui,
        if member {
            auth::invite_already_member()
        } else {
            auth::invite_invited_to()
        },
        text::UI,
        c.muted,
    );
    ui.add_space(space::S2);
    centered(ui, name, layout::HEADING, c.text);
    ui.add_space(space::S2);
    if let Some(description) = server["description"].as_str().filter(|d| !d.is_empty()) {
        centered(ui, description, text::UI, c.text);
        ui.add_space(space::S2);
    }
    let count = server["member_count"].as_i64().unwrap_or(0);
    let people = auth::invite_members(count.max(0) as u64);
    let expiry = if member {
        None
    } else {
        preview["expires_at"].as_str().and_then(invite_expiry)
    };
    let line = match expiry {
        Some(expiry) => format!("{people} · {expiry}"),
        None => people,
    };
    centered(ui, &line, text::UI, c.muted);
}

fn centered(ui: &mut Ui, line: &str, style: TextStyle, color: Color32) {
    let width = ui.available_width();
    let mut job = text::job(line, style, color, Some(width));
    job.halign = egui::Align::Center;
    let block = Block::new(ui, job, style);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, block.height()), Sense::hover());
    block.paint(ui.painter(), pos2(rect.center().x, rect.top()));
}

/// `inviteExpiry`: "läuft morgen ab", "läuft in 6 Tagen ab".
pub fn invite_expiry(expires_at: &str) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(expires_at).ok()?;
    let left = (at.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_milliseconds();
    Some(expiry_text(left))
}

fn expiry_text(left_ms: i64) -> String {
    if left_ms <= 0 {
        return auth::invite_expiry_expired().into();
    }
    let (unit, size) = [(0, 86_400_000i64), (1, 3_600_000), (2, 60_000)]
        .into_iter()
        .find(|(_, ms)| left_ms >= *ms)
        .unwrap_or((2, 60_000));
    let n = ((left_ms as f64 / size as f64).round() as i64).max(1);
    let relative = match unit {
        0 => auth::invite_expiry_days(n),
        1 => format_relative(n, Unit::Hour),
        _ => format_relative(n, Unit::Minute),
    };
    auth::invite_expiry_in(&relative)
}

/// `DeadInvite`.
fn dead(ui: &mut Ui, app: &mut AppCtx, failure: &Failure, signed_in: bool) {
    let code = failure.code.as_str();
    let banned = code == "banned";
    let message = if !signed_in {
        auth::invite_dead_signed_out()
    } else if code == "not_found" {
        auth::invite_not_found()
    } else {
        error_message(code)
    };
    layout::frame(ui, app, "invite-dead", |ui, app| {
        layout::heading(
            ui,
            if banned {
                auth::invite_banned_title()
            } else {
                auth::invite_dead_title()
            },
        );
        let reason = failure.ban_reason.as_deref().map(auth::measure_reason);
        let mut lines = vec![(message, false)];
        if banned {
            // A new link would not help: only the server's moderators can
            // let the account back in (GEL-118).
            lines.extend(reason.as_deref().map(|r| (r, false)));
            lines.push((auth::invite_banned_lift(), true));
        } else if code != "server_blocked" {
            // Nor would one to a server the operator blocked.
            lines.push((auth::invite_ask_for_new(), true));
        }
        result_lines(ui, &lines);
        ui.add_space(space::S6);
        if signed_in {
            if wide_button(ui, auth::invite_to_servers(), false) {
                app.nav.navigate("/");
            }
        } else if wide_button(ui, auth::page_to_sign_in(), false) {
            app.nav.navigate("/login");
        }
    });
}

/// `SkeletonCard` (min-height 300) while the preview loads.
pub(super) fn skeleton(ui: &mut Ui, app: &mut AppCtx) {
    layout::frame(ui, app, "invite-loading", |ui, _app| {
        let theme = Theme::of(ui.ctx());
        let width = ui.available_width();
        // The card padding is 32 here as well; lines of 45/90/70% × 14.
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 300.0 - 66.0), Sense::hover());
        let mut y = rect.center().y - (14.0 * 3.0 + 24.0) / 2.0;
        for share in [0.45, 0.9, 0.7] {
            let line = Rect::from_min_size(pos2(rect.left(), y), Vec2::new(width * share, 14.0));
            ui.painter()
                .rect_filled(line, corner(theme.radius.sm), theme.c.surface);
            y += 14.0 + 12.0;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::expiry_text;

    #[test]
    fn expiry_like_intl() {
        assert_eq!(expiry_text(86_400_000 * 6), "läuft in 6 Tagen ab");
        assert_eq!(expiry_text(86_400_000), "läuft morgen ab");
        assert_eq!(expiry_text(3 * 3_600_000), "läuft in 3 Stunden ab");
        assert_eq!(expiry_text(0), "abgelaufen");
    }

    #[test]
    fn expiry_in_english() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(expiry_text(86_400_000 * 6), "expires in 6 days");
        assert_eq!(expiry_text(86_400_000), "expires tomorrow");
        assert_eq!(expiry_text(2 * 86_400_000), "expires in 2 days");
        assert_eq!(expiry_text(3_600_000), "expires in 1 hour");
        assert_eq!(expiry_text(0), "expired");
    }
}
