//! "Beitrittsanfragen" on the page of what is open (web pages/JoinRequests.tsx):
//! the requests that wait, which the owner and `moderate_members` answer,
//! ask back about (GEL-146) or ban (GEL-121), and the history of the last
//! 30 days. The number that waits follows `jq` (`State::join_requests`).

use std::time::Duration;

use chrono::{DateTime, Utc};
use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{
    ApiError, DecidedJoinRequest, JoinDecision, JoinHistoryPage, JoinRequest, OpState,
};
use gelabber_i18n::{members as moderation, server_settings as texts};
use uuid::Uuid;

use super::Load;
use super::rows::{Closing, list_top, more_menu};
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message};
use crate::screens::chat::time::format_from_now;
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::shell::overlays::{self, confirm::Moderation};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner};
use crate::widgets::field::layout_unit;
use crate::widgets::{Avatar, Button, InlineStatus};

const AVATAR: f32 = 32.0;
const GAP: f32 = 12.0;
/// How narrow a row's name and message get before its buttons go under
/// them.
const TEXT_MIN: f32 = 180.0;
/// A row whose message takes one line.
const ROW: f32 = 57.0;
/// From how many requests on "Alle ablehnen" saves work.
const MANY: usize = 3;
const DECLINE_ALL: &str = "requests-decline-all";

/// What a moderator does with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Accept,
    Decline,
    /// Bans the account, which also deletes its request (GEL-121).
    Ban,
}

/// What was pressed in a request's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pressed {
    Reply(Reply),
    /// "Rückfrage stellen": the conversation with the person.
    Ask,
    Profile,
}

/// An answer on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    One(Uuid, Reply),
    /// "Alle ablehnen": whom it is about.
    All(Vec<Uuid>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    Open,
    History,
}

/// The answered requests read so far.
#[derive(Default)]
struct History {
    pages: Option<JoinHistoryPage>,
    /// A page on its way: whether it goes under the others.
    load: Option<(bool, Pending<Result<JoinHistoryPage, ApiError>>)>,
    failed: bool,
    /// Read since the last request was answered.
    current: bool,
}

impl History {
    /// The first page, or with `more` the one after those read.
    fn fetch(&mut self, app: &AppCtx, server: Uuid, more: bool) {
        let before = self.pages.as_ref().filter(|_| more).and_then(|p| p.next);
        let http = app.client.http().clone();
        self.failed = false;
        self.current = true;
        self.load = Some((
            more,
            Pending::spawn(app.client, async move {
                http.join_history(server, before).await
            }),
        ));
    }

    fn poll(&mut self) {
        let Some((more, load)) = &mut self.load else {
            return;
        };
        let Some(result) = load.take() else {
            return;
        };
        match (result, &mut self.pages) {
            (Ok(page), Some(read)) if *more => {
                read.entries.extend(page.entries);
                read.next = page.next;
            }
            (Ok(page), read) => *read = Some(page),
            (Err(_), _) => self.failed = true,
        }
        self.load = None;
    }
}

/// The queue's state, afresh on every visit.
#[derive(Default)]
pub(super) struct JoinRequests {
    open: Option<Result<Vec<JoinRequest>, ApiError>>,
    load: Load<Vec<JoinRequest>>,
    /// The `jq` changes last seen for this server.
    seen: Option<u64>,
    /// The pending requests: from the queue just read, or the last `jq`.
    count: Option<i64>,
    view: View,
    history: History,
    answer: Option<(Answer, Pending<Result<(), ApiError>>)>,
    /// Whose request the ban question is about.
    banning: Option<Uuid>,
    /// The requests on screen when "Alle ablehnen" was pressed.
    declining: Vec<Uuid>,
    /// Whose conversation opens once the server made it.
    asking: Option<Uuid>,
    status: Status,
    /// The rows of answered requests, closing.
    closing: Closing,
    /// When the section opened: "vor 2 Stunden" needs no live clock.
    opened_at: Option<DateTime<Utc>>,
}

impl JoinRequests {
    /// Whether the queue was read, or could not be.
    pub(super) fn answered(&self) -> bool {
        self.open.is_some()
    }

    /// The open requests for the page's badge, when there are any.
    pub(super) fn pending(&self) -> Option<u64> {
        self.count.filter(|n| *n > 0).map(|n| n as u64)
    }

    fn reload(&mut self, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        self.load = Some(Pending::spawn(app.client, async move {
            http.join_requests(server).await
        }));
    }

    fn send(
        &mut self,
        app: &AppCtx,
        answer: Answer,
        request: impl Future<Output = Result<(), ApiError>> + Send + 'static,
    ) {
        self.status.clear();
        self.answer = Some((answer, Pending::spawn(app.client, request)));
    }

    /// Loads the queue and takes the answers. True once a ban went through,
    /// for the ban list.
    pub(super) fn poll(&mut self, ui: &Ui, app: &mut AppCtx, server: Uuid) -> bool {
        if self.opened_at.is_none() {
            self.opened_at = Some(Utc::now());
        }
        if self.open.is_none() && self.load.is_none() {
            self.reload(app, server);
        }
        // `jq`: the count changed, so the lists read themselves again.
        let frame = app
            .client
            .with_state(|s| s.join_requests.get(&server).copied());
        if let Some(frame) = frame
            && self.seen != Some(frame.changes)
        {
            let first = self.seen.is_none();
            self.seen = Some(frame.changes);
            self.count = Some(frame.pending);
            if !first || self.open.is_some() {
                self.reload(app, server);
                self.history.current = false;
            }
        }
        if let Some(result) = poll(&mut self.load) {
            // The queue just read is the newest count, too.
            if let Ok(list) = &result {
                self.count = Some(list.len() as i64);
            }
            self.open = Some(result);
        }
        self.history.poll();
        if self.view == View::History && !self.history.current && self.history.load.is_none() {
            self.history.fetch(app, server, false);
        }
        self.follow_question(app);
        self.take_confirmed(ui, app, server);
        let banned = self.take_answer(ui, app, server);
        if self.load.is_some() || self.history.load.is_some() || self.answer.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        banned
    }

    /// "Rückfrage stellen": opens the conversation, or makes one.
    fn ask_back(&mut self, app: &mut AppCtx, user: Uuid) {
        let known = app.client.with_state(|s| s.dm_with(user).map(|dm| dm.id));
        match known {
            Some(dm) => app.nav.navigate(&format!("/d/{dm}")),
            None => {
                app.client.reopen_dm(user);
                self.asking = Some(user);
            }
        }
    }

    /// Goes to the conversation once the server gave it.
    fn follow_question(&mut self, app: &mut AppCtx) {
        let Some(user) = self.asking else {
            return;
        };
        let (dm, pending) = app.client.with_state(|s| {
            let pending = matches!(s.op("dm"), Some(OpState::Pending));
            (s.dm_with(user).map(|dm| dm.id), pending)
        });
        if pending {
            return;
        }
        self.asking = None;
        if let Some(dm) = dm {
            app.nav.navigate(&format!("/d/{dm}"));
        }
    }

    /// The answers to the questions "Sperren" and "Alle ablehnen" ask.
    fn take_confirmed(&mut self, ui: &Ui, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        // The same question as a member's ban.
        if let Some(user) = self.banning
            && let Some((yes, moderation)) =
                controls::answer_moderation(ui.ctx(), &format!("request-ban:{user}"))
        {
            self.banning = None;
            if yes {
                let http = http.clone();
                self.send(app, Answer::One(user, Reply::Ban), async move {
                    let delete = moderation.delete.unwrap_or_default();
                    http.ban(server, user, Some(&moderation.reason), delete)
                        .await
                });
            }
        }
        if let Some(yes) = controls::answer(ui.ctx(), DECLINE_ALL) {
            let users = std::mem::take(&mut self.declining);
            if yes {
                self.send(app, Answer::All(users.clone()), async move {
                    http.decline_join_requests(server, &users).await
                });
            }
        }
    }

    fn take_answer(&mut self, ui: &Ui, app: &AppCtx, server: Uuid) -> bool {
        let Some(result) = self.answer.as_mut().and_then(|(_, p)| p.take()) else {
            return false;
        };
        let Some((answer, _)) = self.answer.take() else {
            return false;
        };
        if let Err(e) = &result {
            self.status
                .error(ui, failure_message(&Failure::from_api(e), Utc::now()));
        } else if let Some(Ok(list)) = &mut self.open {
            // Off the list before the buttons come back.
            if let Answer::One(user, _) = &answer
                && let Some(index) = list.iter().position(|r| r.user_id == *user)
            {
                self.closing.closed(ui.ctx(), index, ROW);
            }
            list.retain(|r| match &answer {
                Answer::One(user, _) => r.user_id != *user,
                Answer::All(users) => !users.contains(&r.user_id),
            });
            self.count = Some(list.len() as i64);
        }
        self.reload(app, server);
        self.history.current = false;
        if result.is_ok() && matches!(answer, Answer::One(_, Reply::Accept)) {
            app.client.refresh_server(server);
        }
        result.is_ok() && matches!(answer, Answer::One(_, Reply::Ban))
    }

    /// `JoinRequestQueue`: "Beitrittsanfragen" with "Offen" and "Frühere Anfragen",
    /// then the one chosen.
    pub(super) fn section(&mut self, ui: &mut Ui, app: &mut AppCtx, server: Uuid) {
        self.head(ui);
        ui.add_space(10.0);
        if let Some((message, tone)) = self.status.current(ui) {
            ui.add(InlineStatus::new(Some(&message), tone));
            ui.add_space(10.0);
        }
        match self.view {
            View::Open => self.open_requests(ui, app, server),
            View::History => self.decided(ui, app, server),
        }
    }

    fn head(&mut self, ui: &mut Ui) {
        let c = Theme::of(ui.ctx()).c;
        let title = texts::join_requests_title();
        let block = Block::single(ui, title, text::UI.weight(600.0), c.text);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let at = pos2(row.left(), row.center().y - block.height() / 2.0);
        block.paint(ui.painter(), at);
        let heading = ui.interact(
            Rect::from_min_size(at, block.size()),
            Id::unique("join-requests-title"),
            Sense::hover(),
        );
        crate::widgets::announce(&heading, egui::Role::Heading, title);
        let views = [View::Open, View::History];
        let labels = [texts::join_requests_open(), texts::join_requests_history()];
        let chosen = usize::from(self.view == View::History);
        let left = row.left() + block.width() + GAP;
        let chips = Rect::from_min_max(pos2(left, row.top()), row.max);
        let picked = controls::place(ui, UiBuilder::new().max_rect(chips), |ui| {
            controls::chips(ui, "join-requests-view", &labels, chosen, 32.0)
        });
        if let Some(i) = picked {
            self.view = views[i];
        }
    }

    fn open_requests(&mut self, ui: &mut Ui, app: &mut AppCtx, server: Uuid) {
        let list = match &self.open {
            None => {
                controls::hint(ui, texts::join_requests_loading());
                return;
            }
            Some(Err(_)) => {
                let pending = self.load.is_some();
                if crate::widgets::load_error(ui, texts::join_requests_load_failed(), pending)
                    && !pending
                {
                    self.reload(app, server);
                }
                return;
            }
            Some(Ok(list)) if list.is_empty() => {
                controls::hint(ui, texts::join_requests_empty());
                return;
            }
            Some(Ok(list)) => list.clone(),
        };
        let now = self.opened_at.unwrap_or_else(Utc::now);
        list_top(ui);
        let busy = self.answer.as_ref().map(|(answer, _)| answer.clone());
        for (index, request) in list.iter().enumerate() {
            self.closing.space(ui, index);
            match request_row(ui, app, request, now, busy.as_ref()) {
                Some(Pressed::Reply(reply)) => self.reply(ui, app, server, request, reply),
                Some(Pressed::Ask) => self.ask_back(app, request.user_id),
                Some(Pressed::Profile) => overlays::open_user(ui.ctx(), request.user_id),
                None => {}
            }
        }
        self.closing.space(ui, list.len());
        if list.len() < MANY {
            return;
        }
        ui.add_space(16.0);
        let label = texts::join_requests_decline_all();
        let declining = matches!(busy, Some(Answer::All(_)));
        let button = Button::new(label)
            .small()
            .disabled(busy.is_some())
            .pending(declining.then_some(label));
        if ui.add(button).clicked() {
            self.declining = list.iter().map(|r| r.user_id).collect();
            controls::ask(
                ui.ctx(),
                Confirm::danger(
                    DECLINE_ALL,
                    texts::join_requests_decline_all_title(list.len() as u64),
                    Some(texts::join_requests_decline_all_message()),
                    label,
                ),
            );
        }
    }

    fn reply(&mut self, ui: &Ui, app: &AppCtx, server: Uuid, request: &JoinRequest, reply: Reply) {
        let user = request.user_id;
        let http = app.client.http().clone();
        let answer = Answer::One(user, reply);
        match reply {
            Reply::Accept => self.send(app, answer, async move {
                http.accept_join_request(server, user).await
            }),
            Reply::Decline => self.send(app, answer, async move {
                http.decline_join_request(server, user).await
            }),
            Reply::Ban => {
                self.banning = Some(user);
                controls::ask(
                    ui.ctx(),
                    Confirm::moderation(
                        &format!("request-ban:{user}"),
                        moderation::moderation_ban_title(&request.name),
                        Some(&moderation::moderation_ban_message(&request.name)),
                        moderation::moderation_ban(),
                        Moderation::ban(),
                    ),
                );
            }
        }
    }

    /// "Verlauf": who was let in or turned away in the last 30 days, and by
    /// whom.
    fn decided(&mut self, ui: &mut Ui, app: &AppCtx, server: Uuid) {
        let history = &mut self.history;
        let loading = history.load.is_some();
        let Some(pages) = &history.pages else {
            if !history.failed {
                controls::hint(ui, texts::join_requests_history_loading());
            } else if crate::widgets::load_error(ui, texts::join_requests_history_failed(), loading)
            {
                history.fetch(app, server, false);
            }
            return;
        };
        if pages.entries.is_empty() {
            controls::hint(ui, texts::join_requests_history_empty());
            return;
        }
        list_top(ui);
        let now = self.opened_at.unwrap_or_else(Utc::now);
        for entry in &pages.entries {
            answered_row(ui, app, entry, now);
        }
        if pages.next.is_none() {
            return;
        }
        ui.add_space(16.0);
        let more = if history.failed {
            crate::widgets::load_error(ui, texts::join_requests_history_more_failed(), loading)
        } else {
            let label = texts::join_requests_more();
            let busy = loading.then(texts::join_requests_loading_more);
            ui.add(Button::new(label).small().pending(busy)).clicked()
        };
        if more && !loading {
            history.fetch(app, server, true);
        }
    }
}

/// One request: the person, the time and the message, which
/// open the profile, then the buttons, under them where the row is narrow.
fn request_row(
    ui: &mut Ui,
    app: &AppCtx,
    request: &JoinRequest,
    now: DateTime<Utc>,
    busy: Option<&Answer>,
) -> Option<Pressed> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let user = request.user_id;
    let answer = |label: &'static str, reply: Reply| {
        let pending = busy == Some(&Answer::One(user, reply));
        let button = Button::new(label)
            .small()
            .disabled(busy.is_some())
            .pending(pending.then_some(label));
        let button = if reply == Reply::Accept {
            button.primary()
        } else {
            button
        };
        (button, Pressed::Reply(reply))
    };
    let buttons = [
        answer(texts::join_requests_accept(), Reply::Accept),
        answer(texts::join_requests_decline(), Reply::Decline),
    ];
    // The two, then "…" with the rest.
    let widths: Vec<f32> = buttons
        .iter()
        .map(|(b, _)| b.natural_width(ui))
        .chain([control::SM])
        .collect();
    let buttons_w = widths.iter().sum::<f32>() + 8.0 * (widths.len() - 1) as f32;

    let top = ui.cursor().min;
    let width = ui.available_width();
    let beside = width - AVATAR - GAP - GAP - buttons_w;
    let below = beside < TEXT_MIN;
    let text_w = if below {
        (width - AVATAR - GAP).max(40.0)
    } else {
        beside
    };
    let via = request.invite.as_ref().map(|invite| match &invite.by {
        Some(by) => texts::join_requests_via_invite_from(&by.name),
        None => texts::join_requests_via_invite().to_owned(),
    });
    // A request that came in since the section opened is clamped to it.
    let when = format_from_now(request.created_at.min(now), now);
    let muted = text::UI.weight(400.0);
    let name = Block::single(ui, &request.name, text::UI, c.text);
    let when = Block::single(ui, &when, controls::HINT, c.muted);
    let source = via
        .as_ref()
        .map(|via| Block::wrapped(ui, via, muted, c.muted, text_w));
    let message = (!request.message.is_empty())
        .then(|| Block::wrapped(ui, &request.message, text::BODY, c.muted, text_w));
    let name_h = layout_unit(name.height());
    let below_name = [&source, &message];
    let text_h = name_h
        + below_name
            .iter()
            .filter_map(|block| block.as_ref())
            .map(|block| 2.0 + block.height())
            .sum::<f32>();
    let person_h = (8.0 + text_h.max(AVATAR) + 8.0).max(56.0);
    let person = Rect::from_min_size(top, vec2(AVATAR + GAP + text_w, person_h));
    let mid = person.center().y;

    // The buttons' places: beside the person, or under them in as many
    // lines as they take.
    let mut places = Vec::with_capacity(widths.len());
    let mut at = if below {
        pos2(top.x, person.bottom())
    } else {
        pos2(top.x + width - buttons_w, mid - 16.0)
    };
    for w in widths {
        if below && at.x > top.x && at.x + w > top.x + width {
            at = pos2(top.x, at.y + 40.0);
        }
        places.push(Rect::from_min_size(at, vec2(w, 32.0)));
        at.x += w + 8.0;
    }
    let bottom = if below { at.y + 40.0 } else { person.bottom() };
    let row = Rect::from_min_max(top, pos2(top.x + width, bottom + 1.0));

    let mut pressed = None;
    let id = Id::unique(("join-request-person", user));
    let response = ui.interact(person, id, Sense::click());
    response.widget_info(|| {
        let parts = [Some(&request.name), via.as_ref(), Some(&request.message)];
        let label: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
        egui::WidgetInfo::labeled(egui::Role::Button, true, label.join(" ").trim_end())
    });
    let shown = person.shrink2(vec2(0.0, 4.0)).expand2(vec2(4.0, 0.0));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(shown, corner(theme.radius.sm), c.hover);
    }
    crate::screens::shell::common::focus_visible(ui, &response, shown, theme.radius.sm);
    if response.clicked() {
        pressed = Some(Pressed::Profile);
    }
    Avatar::new(Some(user), &request.name)
        .image(request.avatar_url.as_deref(), app.images)
        .paint(
            ui,
            Rect::from_min_size(pos2(top.x, mid - AVATAR / 2.0), vec2(AVATAR, AVATAR)),
        );
    let x = top.x + AVATAR + GAP;
    let y = mid - text_h / 2.0;
    let line = ui
        .painter()
        .with_clip_rect(person.intersect(ui.clip_rect()));
    name.paint(&line, pos2(x, y));
    let baseline = y + (name.height() - when.height()) / 2.0;
    when.paint(&line, pos2(x + name.width() + 8.0, baseline));
    let mut line_top = y + name_h + 2.0;
    for block in below_name.into_iter().flatten() {
        block.paint(ui.painter(), pos2(x, line_top));
        line_top += block.height() + 2.0;
    }
    let more = places[buttons.len()];
    let label = texts::more_actions_for(&request.name);
    let rest = [
        (texts::join_requests_ask(), Pressed::Ask),
        (moderation::moderation_ban(), Pressed::Reply(Reply::Ban)),
    ];
    if let Some(action) = more_menu(ui, ("join-request", user), more, &label, &rest, |action| {
        matches!(action, Pressed::Reply(Reply::Ban))
    }) {
        pressed = Some(action);
    }
    for ((button, action), place) in buttons.into_iter().zip(places) {
        let response = controls::put(ui, place, button.width(place.width()));
        // `aria-describedby` the person's name.
        let name = request.name.clone();
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(name));
        if response.clicked() {
            pressed = Some(action);
        }
    }
    crate::widgets::rule_h(ui.painter(), c.border, row.x_range(), row.bottom() - 1.0);
    ui.advance_cursor_after_rect(row);
    pressed
}

/// One answered request: the person, then "Abgelehnt von Lena, vor 2
/// Tagen".
fn answered_row(ui: &mut Ui, app: &AppCtx, entry: &DecidedJoinRequest, now: DateTime<Utc>) {
    let c = Theme::of(ui.ctx()).c;
    let outcome = match (entry.decision, &entry.by) {
        (JoinDecision::Accepted, Some(by)) => texts::join_requests_accepted_by(&by.name),
        (JoinDecision::Accepted, None) => texts::join_requests_accepted().to_owned(),
        (JoinDecision::Declined, Some(by)) => texts::join_requests_declined_by(&by.name),
        (JoinDecision::Declined, None) => texts::join_requests_declined().to_owned(),
    };
    let when = format_from_now(entry.decided_at.min(now), now);
    let outcome = format!("{outcome}, {when}");
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 57.0), Sense::hover());
    let read = format!("{}: {outcome}", entry.user.name);
    crate::widgets::announce(&response, egui::Role::Label, &read);
    let mid = row.top() + 28.0;
    Avatar::new(Some(entry.user.id), &entry.user.name)
        .image(entry.user.avatar_url.as_deref(), app.images)
        .paint(
            ui,
            Rect::from_min_size(pos2(row.left(), mid - AVATAR / 2.0), vec2(AVATAR, AVATAR)),
        );
    let name = Block::single(ui, &entry.user.name, text::UI, c.text);
    let outcome = Block::single(ui, &outcome, text::UI.weight(400.0), c.muted);
    let x = row.left() + AVATAR + GAP;
    let y = mid - (name.height() + 2.0 + outcome.height()) / 2.0;
    let painter = ui.painter().with_clip_rect(row.intersect(ui.clip_rect()));
    name.paint(&painter, pos2(x, y));
    outcome.paint(&painter, pos2(x, y + name.height() + 2.0));
    crate::widgets::rule_h(&painter, c.border, row.x_range(), row.bottom() - 1.0);
}
