//! "Events" on a server's overview (GEL-280, web events/EventsSection.tsx,
//! EventDialog.tsx): what is planned, who is going, and the dialog in which
//! whoever manages channels creates one.

use std::time::Duration;

use chrono::{DateTime, Days, Local, NaiveDate, Utc};
use egui::accesskit::Toggled;
use egui::{Color32, Id, Rect, Response, Sense, Ui, UiBuilder, Vec2};
use egui::{pos2, vec2};
use gelabber_client::{
    ChannelKind, EventPerson, EventPlan, OpState, Permission, SAVE_EVENT, ServerDetail, ServerEvent,
};
use gelabber_i18n::{common as common_texts, intl, servers as texts};
use uuid::Uuid;

use super::common::{self, paint_mid};
use super::overlays::confirm;
use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::rules::{self, Failure};
use crate::screens::chat::{calendar, time};
use crate::screens::settings::controls;
use crate::screens::voice::session;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, space};
use crate::widgets::field::field_height;
use crate::widgets::{Button, FormError, Modal, TextField, announce, filled};

/// The server's limits.
const TITLE_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 1000;
const AHEAD_DAYS: u64 = 366;

const HEADING: TextStyle = text::BODY.weight(600.0).line_height(1.3);
const TITLE: TextStyle = HEADING;
const META: TextStyle = text::UI.weight(400.0).line_height(1.4);
const BUTTON: f32 = 32.0;
const AVATAR: f32 = 24.0;
const ACTION_GAP: f32 = 8.0;

// ------------------------------------------------------------- the block

/// "Heute, 20:00", with an end "Heute, 20:00 – 22:00", and with one on
/// another day that day as well (`eventTime`).
pub fn event_time(start: DateTime<Utc>, end: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let from = time::format_ahead(start, now);
    let Some(end) = end else { return from };
    let day = |at: DateTime<Utc>| at.with_timezone(&Local).date_naive();
    let to = if day(start) == day(end) {
        time::format_clock(end)
    } else {
        time::format_ahead(end, now)
    };
    texts::events_from_to(&from, &to)
}

/// The voice channels an event can be in, as the sidebar orders them.
fn voice_channels(detail: &ServerDetail) -> Vec<(String, String)> {
    super::channel_sidebar::channel_order(detail)
        .into_iter()
        .filter_map(|id| {
            let channel = detail.channels.iter().find(|c| c.id == id)?;
            (channel.kind == ChannelKind::Voice)
                .then(|| (id.to_string(), channel.name().to_owned()))
        })
        .collect()
}

/// Whether the user may plan one: there is a voice channel for it.
fn creates(app: &AppCtx, detail: &ServerDetail) -> bool {
    !app.client.with_state(|s| s.previewing(detail.server.id))
        && detail.server.can(Permission::ManageChannels)
        && detail.channels.iter().any(|c| c.kind == ChannelKind::Voice)
}

/// How wide [`plan`] is; none while something is planned, whose heading has
/// the button, or for someone who may not.
pub fn plan_width(ui: &Ui, app: &AppCtx, detail: &ServerDetail) -> Option<f32> {
    let now = app.client.http().server_now();
    let none = app.client.with_state(|s| {
        let events = s.events.get(&detail.server.id);
        events.is_some_and(|events| events.iter().all(|event| event.over_at() <= now))
    });
    (none && creates(app, detail)).then(|| plan_button().natural_width(ui))
}

fn plan_button() -> Button<'static> {
    Button::new(texts::events_create()).small().ghost()
}

/// "Event erstellen" beside the greeting.
pub fn plan(ui: &mut Ui, app: &AppCtx, detail: &ServerDetail, at: Rect) {
    if ui.put(at, plan_button()).clicked() {
        open(ui.ctx(), detail, None, app.client.http().server_now());
    }
}

/// Draws the section `gap` under `y`; nothing until the events are read, or
/// with none planned. Returns the bottom.
pub fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    (left, y, width): (f32, f32, f32),
    gap: f32,
) -> f32 {
    let server = detail.server.id;
    let now = app.client.http().server_now();
    let read = app.client.with_state(|s| {
        let events = s.events.get(&server)?;
        let running = events.iter().filter(|event| event.over_at() > now);
        Some((running.cloned().collect::<Vec<_>>(), s.previewing(server)))
    });
    let Some((events, preview)) = read else {
        return y;
    };
    if events.is_empty() {
        return y;
    }
    let creates = creates(app, detail);
    let c = Theme::of(ui.ctx()).c;
    let top = y + gap;
    let title = texts::events_heading();
    let heading = Block::single(ui, title, HEADING, c.text);
    let head_h = if creates { BUTTON } else { heading.height() };
    let at = pos2(left, top + (head_h - heading.height()) / 2.0);
    heading.paint(ui.painter(), at);
    let read = ui.interact(
        Rect::from_min_size(at, heading.size()),
        Id::unique("overview-events"),
        Sense::hover(),
    );
    announce(&read, egui::Role::Heading, title);
    if creates {
        let button = Button::new(texts::events_create()).small().icon(Icon::Plus);
        let w = button.natural_width(ui);
        let rect = Rect::from_min_size(pos2(left + width - w, top), vec2(w, BUTTON));
        if ui.put(rect, button).clicked() {
            open(ui.ctx(), detail, None, now);
        }
    }
    let top = top + head_h + 10.0;
    // A start, an end and the day's name show when they come.
    let next = events
        .iter()
        .flat_map(|event| [event.starts_at, event.over_at()])
        .filter_map(|at| (at - now).to_std().ok())
        .fold(Duration::from_secs(60), Duration::min);
    ui.ctx().request_repaint_after(next);
    card(ui, app, detail, &events, preview, now, (left, top, width))
}

/// One event's parts, laid out before the card is painted.
struct Row {
    title: Block,
    /// Its time, "Läuft", channel and creator: where each stands, from the
    /// row's text on, with the speaker before the channel.
    meta: Vec<(Vec2, Block, bool)>,
    meta_height: f32,
    description: Option<Block>,
    going: Option<Block>,
    actions: Vec<(Action, f32)>,
    text_height: f32,
    height: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Edit,
    Going,
    Join,
}

impl Action {
    fn button(self, event: &ServerEvent, preview: bool) -> Button<'static> {
        match self {
            Self::Edit => Button::new(texts::events_edit()).small().ghost(),
            Self::Going => {
                let button = Button::new(texts::events_going()).small().disabled(preview);
                if event.going {
                    button.icon(Icon::Check)
                } else {
                    button
                }
            }
            Self::Join => Button::new(texts::overview_join()).small(),
        }
    }
}

/// As someone going or the creator is shown to the reader in the server.
fn person(app: &AppCtx, detail: &ServerDetail, who: &EventPerson) -> (String, Option<String>) {
    app.client.with_state(|s| {
        let member = detail.members.iter().find(|m| m.user_id == who.id);
        match member.map(|m| s.shown_member(m)) {
            Some(shown) => (shown.name.to_owned(), shown.avatar_url.map(str::to_owned)),
            None => (who.name.clone(), who.avatar_url.clone()),
        }
    })
}

fn lay_out(
    ui: &Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    event: &ServerEvent,
    preview: bool,
    now: DateTime<Utc>,
    width: f32,
) -> Row {
    let c = Theme::of(ui.ctx()).c;
    let server = detail.server.id;
    let me = app.client.with_state(|s| s.me().map(|me| me.id));
    let begun = event.starts_at <= now;
    let mut actions = Vec::new();
    if event.editable && !preview {
        actions.push(Action::Edit);
    }
    actions.push(Action::Going);
    if begun
        && session::can_join(app, server)
        && !session::in_own_call(app, server, event.channel_id)
    {
        actions.push(Action::Join);
    }
    let actions: Vec<(Action, f32)> = actions
        .into_iter()
        .map(|action| (action, action.button(event, preview).natural_width(ui)))
        .collect();
    let actions_w = actions.iter().map(|(_, w)| w + ACTION_GAP).sum::<f32>() - ACTION_GAP;
    let narrow = narrow(width);
    let inner = width;
    let text_w = if narrow {
        inner
    } else {
        inner - actions_w - 16.0
    }
    .max(80.0);

    let title = Block::wrapped(ui, &event.title, TITLE, c.text, text_w);
    let mut parts = vec![(
        Block::single(
            ui,
            &event_time(event.starts_at, event.ends_at, now),
            META,
            c.muted,
        ),
        false,
    )];
    if begun {
        let running = texts::events_running();
        parts.push((
            Block::single(ui, running, META.weight(600.0), c.online_text),
            false,
        ));
    }
    if let Some(channel) = detail.channels.iter().find(|c| c.id == event.channel_id) {
        let name = common::line(ui, channel.name(), META, c.muted, text_w - 17.0);
        parts.push((name, true));
    }
    if let Some(creator) = &event.creator {
        let by = if Some(creator.id) == me {
            texts::events_by_you().to_owned()
        } else {
            texts::events_by(&person(app, detail, creator).0)
        };
        parts.push((common::line(ui, &by, META, c.muted, text_w), false));
    }
    let (mut x, mut y) = (0.0, 0.0);
    let mut meta = Vec::new();
    for (block, speaker) in parts {
        let icon = if speaker { 17.0 } else { 0.0 };
        if x > 0.0 && x + icon + block.width() > text_w {
            x = 0.0;
            y += META.line_px() + 2.0;
        }
        let next = x + icon + block.width() + 12.0;
        meta.push((vec2(x, y), block, speaker));
        x = next;
    }
    let meta_height = y + META.line_px();
    let description = (!event.description.is_empty())
        .then(|| Block::wrapped(ui, &event.description, META, c.text, text_w));
    let going = (event.going_count > 0).then(|| {
        let count = texts::events_going_count(event.going_count);
        Block::single(ui, &count, text::META.line_height(1.3), c.muted)
    });
    let text_height = title.height()
        + 4.0
        + meta_height
        + description.as_ref().map_or(0.0, |d| 4.0 + d.height())
        + going.as_ref().map_or(0.0, |_| 8.0 + AVATAR);
    let height = 2.0 * space::S2
        + if narrow {
            text_height + 8.0 + BUTTON
        } else {
            text_height.max(BUTTON)
        };
    Row {
        title,
        meta,
        meta_height,
        description,
        going,
        actions,
        text_height,
        height,
    }
}

/// The buttons go under the text (`@container (max-width: 560px)`).
fn narrow(width: f32) -> bool {
    width <= 560.0
}

fn card(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    events: &[ServerEvent],
    preview: bool,
    now: DateTime<Utc>,
    (left, top, width): (f32, f32, f32),
) -> f32 {
    let rows: Vec<Row> = events
        .iter()
        .map(|event| lay_out(ui, app, detail, event, preview, now, width))
        .collect();
    let mut y = top;
    for (event, row) in events.iter().zip(&rows) {
        let rect = Rect::from_min_size(pos2(left, y), vec2(width, row.height));
        match paint(ui, app, detail, event, row, preview, rect) {
            Some(Action::Edit) => open(ui.ctx(), detail, Some(event), now),
            Some(Action::Going) => {
                app.client
                    .set_going(detail.server.id, event.id, !event.going);
            }
            Some(Action::Join) => {
                session::join_and_open(ui.ctx(), app, detail.server.id, event.channel_id);
            }
            None => {}
        }
        y += row.height;
    }
    y
}

/// Paints one event; returns the button that was clicked.
fn paint(
    ui: &mut Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    event: &ServerEvent,
    row: &Row,
    preview: bool,
    rect: Rect,
) -> Option<Action> {
    let c = Theme::of(ui.ctx()).c;
    let id = Id::unique(("overview-event", event.id));
    let (x, mut y) = (rect.left(), rect.top() + space::S2);
    let said = |ui: &Ui, part: &str, role: egui::Role, at: Rect, words: &str| {
        announce(&ui.interact(at, id.with(part), Sense::hover()), role, words);
    };
    let at = Rect::from_min_size(pos2(x, y), row.title.size());
    row.title.paint(ui.painter(), at.min);
    said(ui, "title", egui::Role::Heading, at, &event.title);
    y = at.bottom() + 4.0;
    let mut words = Vec::new();
    let mut right = x;
    for (offset, block, speaker) in &row.meta {
        let mut at = pos2(x, y) + *offset;
        if *speaker {
            let icon = pos2(at.x, at.y + META.line_px() / 2.0 - 6.5);
            icons::paint(ui.painter(), Icon::Speaker, icon, 13.0, c.muted);
            at.x += 17.0;
        }
        block.paint(ui.painter(), at);
        right = right.max(at.x + block.width());
        words.push(block.visible_text());
    }
    let at = Rect::from_min_max(pos2(x, y), pos2(right, y + row.meta_height));
    said(ui, "meta", egui::Role::Label, at, &words.join(", "));
    y = at.bottom();
    if let Some(description) = &row.description {
        let at = Rect::from_min_size(pos2(x, y + 4.0), description.size());
        description.paint(ui.painter(), at.min);
        said(ui, "description", egui::Role::Label, at, &event.description);
        y = at.bottom();
    }
    if let Some(going) = &row.going {
        y += 8.0;
        let mut ax = x;
        for who in &event.people {
            let (name, avatar) = person(app, detail, who);
            let at = Rect::from_min_size(pos2(ax, y), Vec2::splat(AVATAR));
            common::avatar(
                ui,
                app.images,
                at,
                Some(who.id),
                &who.name,
                avatar.as_deref(),
                10.0,
                1.0,
                c.bg,
            );
            let hover = ui.interact(at, id.with(("person", who.id)), Sense::hover());
            announce(&hover, egui::Role::Label, &name);
            hover.on_hover_text(&name);
            ax += AVATAR + 4.0;
        }
        ax += 4.0;
        paint_mid(ui.painter(), going, ax, y + AVATAR / 2.0);
        let at = Rect::from_min_size(pos2(ax, y), vec2(going.width(), AVATAR));
        said(ui, "going", egui::Role::Label, at, &going.visible_text());
    }

    let mut at = if narrow(rect.width()) {
        pos2(x, rect.top() + space::S2 + row.text_height + 8.0)
    } else {
        let all = row.actions.iter().map(|(_, w)| w + ACTION_GAP).sum::<f32>() - ACTION_GAP;
        pos2(rect.right() - all, rect.top() + space::S2)
    };
    let mut clicked = None;
    for (action, w) in &row.actions {
        let slot = Rect::from_min_size(at, vec2(*w, BUTTON));
        let response = ui.put(slot, action.button(event, preview));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_description(event.title.clone());
            if *action == Action::Going {
                node.set_toggled(Toggled::from(event.going));
            }
        });
        if response.clicked() {
            clicked = Some(*action);
        }
        at.x += w + ACTION_GAP;
    }
    clicked
}

// ------------------------------------------------------------ the dialog

/// A day and a time of day as they are picked, and the moment they started
/// as: left alone, it keeps its seconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct When {
    /// For the end `None` until one is picked: the first day on which it
    /// is after the start.
    day: Option<NaiveDate>,
    clock: String,
}

impl When {
    fn at(at: DateTime<Utc>) -> Self {
        Self {
            day: Some(at.with_timezone(&Local).date_naive()),
            clock: time::format_clock(at),
        }
    }
}

/// What the form holds.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Form {
    title: String,
    description: String,
    /// The voice channel's id, as [`controls::select`] has it.
    channel: String,
    start: When,
    end: When,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    Start,
    End,
}

/// "Event erstellen", or "Event bearbeiten" with an `event`.
pub struct EventDialog {
    pub server: Uuid,
    event: Option<ServerEvent>,
    form: Form,
    /// The form as it opened.
    first: Form,
    /// The day whose month is open.
    calendar: Option<Edge>,
    /// Whether the last submit found something wrong here: from then on
    /// each field says so.
    tried: bool,
    sending: bool,
    /// Why the server refused what was sent, and what that was.
    refused: Option<(Failure, Form)>,
    /// "Event absagen?" is open over it.
    cancelling: bool,
}

const CHANNEL: &str = "event-channel";

fn open(
    ctx: &egui::Context,
    detail: &ServerDetail,
    event: Option<&ServerEvent>,
    now: DateTime<Utc>,
) {
    let dialog = EventDialog::new(detail, event, now);
    state::with(ctx, |s| s.dialog = Some(Dialog::Event(Box::new(dialog))));
}

/// "Event erstellen" on `server`, from its menu.
pub(super) fn open_new(ctx: &egui::Context, app: &AppCtx, server: Uuid) {
    let now = app.client.http().server_now();
    if let Some(detail) = app.client.with_state(|s| s.detail(server).cloned()) {
        open(ctx, &detail, None, now);
    }
}

/// The codes of a form's wrong fields, by the server's names.
type Problems = Vec<(&'static str, &'static str)>;

impl EventDialog {
    fn new(detail: &ServerDetail, event: Option<&ServerEvent>, now: DateTime<Utc>) -> Self {
        let form = match event {
            Some(event) => Form {
                title: event.title.clone(),
                description: event.description.clone(),
                channel: event.channel_id.to_string(),
                start: When::at(event.starts_at),
                end: event.ends_at.map(When::at).unwrap_or_default(),
            },
            None => Form {
                title: String::new(),
                description: String::new(),
                channel: voice_channels(detail)
                    .first()
                    .map(|(id, _)| id.clone())
                    .unwrap_or_default(),
                start: When::at(crate::screens::chat::schedule::when::full_hour(now)),
                end: When::default(),
            },
        };
        Self {
            server: detail.server.id,
            event: event.cloned(),
            first: form.clone(),
            form,
            calendar: None,
            tried: false,
            sending: false,
            refused: None,
            cancelling: false,
        }
    }

    /// The start as it goes to the server; `None` for no time of day.
    fn starts_at(&self) -> Option<DateTime<Utc>> {
        if let Some(event) = &self.event
            && self.form.start == self.first.start
        {
            return Some(event.starts_at);
        }
        let day = self.form.start.day?;
        Some(calendar::instant(day, &self.form.start.clock)?.to_utc())
    }

    /// The day the end is on.
    fn end_day(&self) -> Option<NaiveDate> {
        let end = &self.form.end;
        end.day.or_else(|| {
            let day = self.form.start.day?;
            let same = calendar::instant(day, &end.clock).map(|at| at.to_utc());
            let over_night = same.zip(self.starts_at()).is_some_and(|(e, s)| e <= s);
            if over_night {
                day.succ_opt()
            } else {
                Some(day)
            }
        })
    }

    /// The end as it goes to the server: `Ok(None)` without one, `Err` for
    /// no time of day.
    fn ends_at(&self) -> Result<Option<DateTime<Utc>>, ()> {
        let end = &self.form.end;
        if end.clock.trim().is_empty() {
            return Ok(None);
        }
        if let Some(event) = &self.event
            && *end == self.first.end
        {
            return Ok(event.ends_at);
        }
        let at = self
            .end_day()
            .and_then(|day| calendar::instant(day, &end.clock));
        at.map(|at| Some(at.to_utc())).ok_or(())
    }

    /// What is sent, or what is wrong with it.
    fn plan(&self) -> Result<EventPlan, Problems> {
        let title = self.form.title.trim();
        let mut problems = Problems::new();
        if title.is_empty() {
            problems.push(("title", "required"));
        }
        let (starts_at, ends_at) = (self.starts_at(), self.ends_at());
        if starts_at.is_none() {
            problems.push(("starts_at", "clock"));
        }
        match ends_at {
            Err(()) => problems.push(("ends_at", "clock")),
            Ok(Some(end)) if starts_at.is_some_and(|start| end <= start) => {
                problems.push(("ends_at", "too_soon"));
            }
            Ok(_) => {}
        }
        match (starts_at, ends_at, self.form.channel.parse()) {
            (Some(starts_at), Ok(ends_at), Ok(channel_id)) if problems.is_empty() => {
                Ok(EventPlan {
                    title: title.to_owned(),
                    description: self.form.description.trim().to_owned(),
                    channel_id,
                    starts_at,
                    ends_at,
                })
            }
            _ => Err(problems),
        }
    }

    /// The sentence under `field`: what is wrong with it here, once it was
    /// tried, or what the server said to it as it stands.
    fn problem(&self, field: &str) -> Option<String> {
        let problems = if self.tried {
            self.plan().err().unwrap_or_default()
        } else {
            Problems::new()
        };
        if let Some((_, code)) = problems.iter().find(|(name, _)| *name == field) {
            return Some(match *code {
                "clock" => gelabber_i18n::chat::time_clock_invalid().to_owned(),
                code => rules::field_message(field, code),
            });
        }
        let (failure, sent) = self.refused.as_ref()?;
        let code = failure.fields.get(field)?;
        (*sent == self.form).then(|| rules::field_message(field, code))
    }

    /// Takes the answer to what was sent; false once it went through.
    fn follow(&mut self, app: &AppCtx) -> bool {
        if !self.sending {
            return true;
        }
        match app.client.with_state(|s| s.op(SAVE_EVENT).cloned()) {
            Some(OpState::Pending) => return true,
            Some(OpState::Failed(error)) => {
                self.refused = Some((Failure::from_api(&error), self.form.clone()));
            }
            Some(OpState::Done) | None => return false,
        }
        app.client.clear_op(SAVE_EVENT);
        self.sending = false;
        true
    }

    /// The fields; true when Enter was pressed in the title.
    fn fields(&mut self, ui: &mut Ui, channels: &[(String, String)], now: DateTime<Utc>) -> bool {
        ui.spacing_mut().item_spacing.y = 0.0;
        let error = self.problem("title");
        let title = TextField::new("event-title", &mut self.form.title)
            .label(texts::events_title())
            .error(error.as_deref())
            .autofocus(true)
            .char_limit(TITLE_MAX)
            .show(ui);
        ui.add_space(space::S4);
        self.when(ui, Edge::Start, now);
        ui.add_space(space::S4);
        self.when(ui, Edge::End, now);
        ui.add_space(space::S4);
        label(ui, texts::events_channel());
        controls::select_named(
            ui,
            CHANNEL,
            Some(texts::events_channel()),
            channels,
            &mut self.form.channel,
        );
        problem(ui, self.problem("channel_id"));
        ui.add_space(space::S4);
        label(ui, texts::events_description());
        let error = self.problem("description");
        controls::textarea_with(
            ui,
            "event-description",
            texts::events_description(),
            &mut self.form.description,
            84.0,
            error.is_some(),
            controls::TextareaExtras {
                char_limit: Some(DESCRIPTION_MAX),
                ..Default::default()
            },
        );
        problem(ui, error);
        // What the server said to no field, as "too many events".
        if let Some((failure, _)) = &self.refused
            && failure.fields.is_empty()
        {
            ui.add_space(space::S4);
            ui.add(
                FormError::new(&rules::failure_message(failure, now))
                    .on(Theme::of(ui.ctx()).c.elevated)
                    .reference(rules::shown_reference(failure)),
            );
        }
        title.submitted
    }

    /// A row with the day, which opens its month under it, and the time.
    fn when(&mut self, ui: &mut Ui, edge: Edge, now: DateTime<Utc>) {
        let (name, day_name, field) = match edge {
            Edge::Start => (
                texts::events_start(),
                texts::events_start_day(),
                "starts_at",
            ),
            Edge::End => (texts::events_end(), texts::events_end_day(), "ends_at"),
        };
        let today = now.with_timezone(&Local).date_naive();
        let shown = match edge {
            Edge::Start => self.form.start.day,
            Edge::End => self.end_day(),
        };
        let day = shown.unwrap_or(today);
        label(ui, name);
        let error = self.problem(field);
        let width = ui.available_width();
        let height = field_height(&Theme::of(ui.ctx()));
        let row = Rect::from_min_size(ui.cursor().min, vec2(width, height));
        let clock_w = 104.0;
        let words = intl::format_date(&calendar::date_fields(day), intl::DateStyle::Full);
        let said = format!("{day_name}: {words}");
        let button = Button::new(&words)
            .name(&said)
            .height(height)
            .width(width - clock_w - space::S2);
        let slot = Rect::from_min_size(row.min, vec2(width - clock_w - space::S2, height));
        let picker = ui.put(slot, button);
        let open = self.calendar == Some(edge);
        ui.ctx()
            .accesskit_node_builder(picker.id, |node| node.set_expanded(open));
        if picker.clicked() {
            self.calendar = (!open).then_some(edge);
        }
        let when = match edge {
            Edge::Start => &mut self.form.start,
            Edge::End => &mut self.form.end,
        };
        let slot = Rect::from_min_max(pos2(row.right() - clock_w, row.top()), row.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(slot));
        TextField::new(("event-clock", field), &mut when.clock)
            .name(name)
            .placeholder("--:--") // i18n-ok
            .invalid(error.is_some())
            .char_limit(8)
            .show(&mut child);
        ui.advance_cursor_after_rect(row);
        if open {
            ui.add_space(space::S2);
            let mut picked = day;
            // An event that began keeps its day until another is picked.
            let last = today + Days::new(AHEAD_DAYS);
            calendar::show(ui, &mut picked, today.min(day)..=last.max(day));
            if picked != day {
                when.day = Some(picked);
            }
        }
        problem(ui, error);
    }
}

fn label(ui: &mut Ui, words: &str) {
    crate::widgets::field::label(ui, words);
    ui.add_space(space::S1_5);
}

/// The error under a field.
fn problem(ui: &mut Ui, words: Option<String>) {
    let Some(words) = words else { return };
    ui.add_space(space::S1_5);
    let color: Color32 = Theme::of(ui.ctx()).c.danger;
    let shown: Response = text::label(ui, &words, text::META, color);
    announce(&shown, egui::Role::Alert, &words);
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &mut AppCtx, dialog: &mut EventDialog) -> bool {
    let ctx = ui.ctx().clone();
    if !dialog.follow(app) {
        app.client.clear_op(SAVE_EVENT);
        return false;
    }
    let now = app.client.http().server_now();
    let channels = app
        .client
        .with_state(|s| s.detail(dialog.server).map(voice_channels));
    let channels = channels.unwrap_or_default();
    let (heading, confirm) = match dialog.event {
        Some(_) => (texts::events_edit_title(), common_texts::save()),
        None => (texts::events_create(), texts::events_create()),
    };
    let (sending, editing) = (dialog.sending, dialog.event.is_some());
    let (mut close, mut submit, mut cancel) = (false, false, false);
    controls::select_takes_escape(&ctx, CHANNEL);
    let start = &dialog.form.start;
    // A day is always there: the calendar has no empty choice.
    let ready = filled(&[&dialog.form.title, &start.clock]);
    let output = Modal::new("event-dialog", heading)
        .width(crate::widgets::ModalWidth::Wide)
        .dirty(dialog.form != dialog.first)
        .covered(dialog.cancelling)
        .show(
            &ctx,
            |ui| dialog.fields(ui, &channels, now),
            Some(&mut |ui: &mut Ui| {
                // From the right.
                let save = Button::new(confirm)
                    .primary()
                    .needs(ready)
                    .pending(sending.then_some(confirm));
                submit |= ui.add(save).clicked() && !sending;
                close |= ui
                    .add(Button::new(common_texts::cancel()).ghost())
                    .clicked();
                if editing {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let button = Button::new(texts::events_cancel())
                            .danger()
                            .disabled(sending);
                        cancel |= ui.add(button).clicked();
                    });
                }
            }),
        );
    submit |= output.inner && !sending;
    if submit {
        match dialog.plan() {
            Ok(plan) => {
                let event = dialog.event.as_ref().map(|event| event.id);
                app.client.save_event(dialog.server, event, plan);
                dialog.sending = true;
                dialog.refused = None;
            }
            Err(_) => dialog.tried = true,
        }
    }
    dialog.cancelling |= cancel;
    if dialog.cancelling
        && let Some(event) = &dialog.event
        && let Some(sure) = confirm::dialog(
            &ctx,
            texts::events_cancel_title(),
            Some(texts::events_cancel_hint()),
            texts::events_cancel(),
            false,
            false,
        )
    {
        dialog.cancelling = false;
        if sure {
            app.client.cancel_event(dialog.server, event.id);
            dialog.sending = true;
            dialog.refused = None;
        }
    }
    !(close || output.close_requested)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(date: &str, clock: &str) -> DateTime<Utc> {
        let day = date.parse().unwrap();
        calendar::instant(day, clock).unwrap().to_utc()
    }

    fn dialog(event: Option<ServerEvent>, start: DateTime<Utc>) -> EventDialog {
        let form = Form {
            title: "Spieleabend".into(),
            description: String::new(),
            channel: Uuid::from_u128(1).to_string(),
            start: When::at(start),
            end: event
                .as_ref()
                .and_then(|event| event.ends_at)
                .map(When::at)
                .unwrap_or_default(),
        };
        EventDialog {
            server: Uuid::from_u128(2),
            event,
            first: form.clone(),
            form,
            calendar: None,
            tried: false,
            sending: false,
            refused: None,
            cancelling: false,
        }
    }

    /// An end that is not after the start on its day is on the next one,
    /// until a day is picked for it.
    #[test]
    fn an_end_after_midnight_is_on_the_next_day() {
        let mut edit = dialog(None, at("2026-12-24", "20:00"));
        assert_eq!(edit.plan().unwrap().ends_at, None);
        edit.form.end.clock = "22:30".into();
        let plan = edit.plan().unwrap();
        assert_eq!(plan.ends_at, Some(at("2026-12-24", "22:30")));
        edit.form.end.clock = "01:00".into();
        let plan = edit.plan().unwrap();
        assert_eq!(plan.ends_at, Some(at("2026-12-25", "01:00")));
        edit.form.end.day = "2026-12-24".parse().ok();
        assert_eq!(edit.plan().unwrap_err(), [("ends_at", "too_soon")]);
        edit.form.end.clock = "spät".into();
        edit.form.start.clock = String::new();
        edit.form.title = " ".into();
        assert_eq!(
            edit.plan().unwrap_err(),
            [
                ("title", "required"),
                ("starts_at", "clock"),
                ("ends_at", "clock")
            ]
        );
    }

    /// GEL-260: the form writes and reads times on the account's clock.
    #[test]
    fn times_are_set_on_a_twelve_hour_clock() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let _clock = intl::clock_on_this_thread(intl::TimeFormat::H12);
        let mut edit = dialog(None, at("2026-12-24", "8:00 pm"));
        assert_eq!(edit.form.start.clock, "8:00 pm");
        edit.form.end.clock = "10:30 pm".into();
        let plan = edit.plan().unwrap();
        assert_eq!(plan.starts_at, at("2026-12-24", "20:00"));
        assert_eq!(plan.ends_at, Some(at("2026-12-24", "22:30")));
        edit.form.end.clock = "10:30".into();
        assert_eq!(edit.plan().unwrap_err(), [("ends_at", "clock")]);
    }

    /// A start with seconds, as another app may set it, does not move
    /// because the title was changed.
    #[test]
    fn a_time_left_alone_is_sent_as_it_was() {
        let start = at("2026-12-24", "20:00") + chrono::TimeDelta::seconds(17);
        let event = ServerEvent {
            id: Uuid::from_u128(3),
            server_id: Uuid::from_u128(2),
            channel_id: Uuid::from_u128(1),
            title: "Spieleabend".into(),
            description: String::new(),
            starts_at: start,
            ends_at: None,
            creator: None,
            editable: true,
            going: false,
            going_count: 0,
            people: Vec::new(),
        };
        let mut edit = dialog(Some(event), start);
        edit.form.title = "Filmabend".into();
        assert_eq!(edit.plan().unwrap().starts_at, start);
        edit.form.start.clock = "20:30".into();
        assert_eq!(edit.plan().unwrap().starts_at, at("2026-12-24", "20:30"));
    }
}
