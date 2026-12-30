//! The dialogs of polls (GEL-90; components/PollDialog.tsx, PollCard.tsx):
//! "Umfrage erstellen", who voted for an answer, and the question before a
//! poll ends.

use egui::{Context, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{ApiError, Author, Client, NewPoll, OpState, PollVoters};
use gelabber_i18n::{chat, common, polls as texts};
use uuid::Uuid;

use super::ChatState;
use crate::icons::Icon;
use crate::images::Images;
use crate::rules::{self, Failure};
use crate::screens::settings::controls;
use crate::screens::shell::overlays;
use crate::task::{self, Pending};
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::avatar::AvatarSize;
use crate::widgets::field::field_id;
use crate::widgets::tooltip::{self, Tooltip};
use crate::widgets::{Avatar, Button, FormError, IconButton, Link, Modal, TextField};

/// The server's limits, in characters and answers.
const QUESTION_MAX: usize = 300;
const ANSWER_MAX: usize = 55;
const ANSWERS_MIN: usize = 2;
const ANSWERS_MAX: usize = 10;
/// The op key of `Client::create_poll`.
const OP: &str = "poll_create";
const DURATION: &str = "poll-duration";
const GAP: f32 = 12.0;

/// The open dialogs of a conversation's polls.
pub(super) fn show(
    ctx: &Context,
    client: &Client,
    images: &Images,
    chat: &mut ChatState,
    channel: Uuid,
) {
    create(ctx, client, chat, channel);
    let pane = chat.panes.entry(channel).or_default();
    if let Some(peek) = pane.poll_peek.as_mut()
        && !peek.show(ctx, client)
    {
        pane.poll_peek = None;
    }
    if let Some(voters) = pane.poll_voters.as_mut()
        && !voters.show(ctx, client, images, channel)
    {
        pane.poll_voters = None;
    }
    if let Some(id) = pane.confirm_end_poll {
        let now = client.http().server_now();
        let running = client.with_state(|s| {
            s.find_message(id)
                .and_then(|m| m.poll.as_ref())
                .is_some_and(|p| !p.ended(now))
        });
        let answer = if running {
            overlays::confirm::dialog(ctx, texts::end_title(), None, texts::end(), false, false)
        } else {
            Some(false)
        };
        if answer == Some(true) {
            client.end_poll(id);
        }
        if answer.is_some() {
            pane.confirm_end_poll = None;
        }
    }
}

fn create(ctx: &Context, client: &Client, chat: &mut ChatState, channel: Uuid) {
    let Some(dialog) = chat
        .composers
        .get_mut(&channel)
        .and_then(|composer| composer.poll.as_mut())
    else {
        return;
    };
    let mut open = dialog.show(ctx, client, channel);
    if dialog.sending {
        match client.with_state(|s| s.op(OP).cloned()) {
            Some(OpState::Done) => {
                client.clear_op(OP);
                open = false;
                chat.panes.entry(channel).or_default().go_latest();
                chat.contexts.remove(&channel);
            }
            Some(OpState::Failed(error)) => {
                client.clear_op(OP);
                dialog.sending = false;
                dialog.error = Some(error);
            }
            Some(OpState::Pending) | None => {}
        }
    }
    if !open && let Some(composer) = chat.composers.get_mut(&channel) {
        composer.poll = None;
    }
}

/// "Umfrage erstellen" being filled in.
pub struct CreatePoll {
    question: String,
    answers: Vec<String>,
    multiple: bool,
    hours: String,
    /// What was sent last, and its nonce: sent again as it was, it is the
    /// same poll, for the answer may only have been lost.
    sent: Option<(NewPoll, Uuid)>,
    sending: bool,
    /// Why `sent` was turned down.
    error: Option<ApiError>,
}

impl CreatePoll {
    /// Starts with the question "/poll" was given.
    pub fn new(question: &str) -> Self {
        Self {
            question: question.split_whitespace().collect::<Vec<_>>().join(" "),
            answers: vec![String::new(); ANSWERS_MIN],
            multiple: false,
            hours: "24".into(),
            sent: None,
            sending: false,
            error: None,
        }
    }

    /// The poll as it is sent, without the answers left empty.
    fn poll(&self) -> NewPoll {
        NewPoll {
            question: self.question.trim().to_owned(),
            answers: self
                .answers
                .iter()
                .map(|a| a.trim().to_owned())
                .filter(|a| !a.is_empty())
                .collect(),
            multiple: self.multiple,
            duration_hours: self.hours.parse().unwrap_or(24),
        }
    }

    /// False once it is closed.
    fn show(&mut self, ctx: &Context, client: &Client, channel: Uuid) -> bool {
        let poll = self.poll();
        let ready = !poll.question.is_empty()
            && length(&poll.question) <= QUESTION_MAX
            && poll.answers.len() >= ANSWERS_MIN
            && poll.answers.iter().all(|a| length(a) <= ANSWER_MAX);
        let dirty = !poll.question.is_empty() || !poll.answers.is_empty();
        let sending = self.sending;
        controls::select_takes_escape(ctx, DURATION);
        let (mut cancel, mut send) = (false, false);
        let output = Modal::new("create-poll", texts::create_title())
            .dirty(dirty)
            .show(
                ctx,
                |ui| self.form(ui, &poll),
                Some(&mut |ui: &mut Ui| {
                    let create = Button::new(texts::create())
                        .primary()
                        .disabled(!ready)
                        .pending(sending.then_some(texts::create()));
                    send |= ui.add(create).clicked() && !sending;
                    cancel |= ui.add(Button::new(common::cancel()).ghost()).clicked();
                }),
            );
        if send {
            let poll = self.poll();
            let nonce = match &self.sent {
                Some((sent, nonce)) if *sent == poll => *nonce,
                _ => Uuid::new_v4(),
            };
            client.create_poll(channel, poll.clone(), nonce);
            self.sent = Some((poll, nonce));
            self.sending = true;
            self.error = None;
        }
        !(cancel || output.close_requested)
    }

    fn form(&mut self, ui: &mut Ui, poll: &NewPoll) {
        ui.spacing_mut().item_spacing.y = 0.0;
        // What the server said holds for the poll it was sent.
        let refused = self
            .error
            .as_ref()
            .filter(|_| self.sent.as_ref().is_some_and(|(sent, _)| sent == poll))
            .map(Failure::from_api);
        let field_error = |field: &str| {
            let code = refused.as_ref()?.fields.get(field)?;
            Some(rules::field_message(field, code))
        };
        let too_long = |field: &str, text: &str, max: usize| {
            (length(text) > max).then(|| rules::field_message(field, "too_long"))
        };

        let error =
            too_long("question", &poll.question, QUESTION_MAX).or_else(|| field_error("question"));
        let left = QUESTION_MAX.saturating_sub(length(&poll.question));
        let hint = (left < 50).then(|| chat::composer_chars_left(left as u64));
        let mut focus = None;
        let question = TextField::new("poll-question", &mut self.question)
            .label(texts::question())
            .hint(hint.as_deref())
            .error(error.as_deref())
            .autofocus(true)
            .show(ui);
        if question.submitted {
            focus = Some(0);
        }

        let mut remove = None;
        let count = self.answers.len();
        for (i, answer) in self.answers.iter_mut().enumerate() {
            ui.add_space(GAP);
            let width = ui.available_width();
            let right = ui.max_rect().right();
            let removable = i >= ANSWERS_MIN;
            let error = too_long("answers", answer.trim(), ANSWER_MAX);
            let label = texts::answer(i + 1);
            let field = ui
                .scope(|ui| {
                    ui.set_max_width(width - if removable { 34.0 + 6.0 } else { 0.0 });
                    TextField::new(("poll-answer", i), answer)
                        .label(&label)
                        .error(error.as_deref())
                        .show(ui)
                })
                .inner;
            // Enter goes on to the next answer, and from the last one
            // nowhere: only the button makes the poll.
            if field.submitted {
                focus = Some((i + 1).min(count - 1));
            }
            if removable {
                let at = pos2(right - 17.0, field.response.rect.center().y);
                let close = ui.add(
                    IconButton::new(Icon::Close, &texts::remove_answer(i + 1))
                        .icon_size(14.0)
                        .at(Rect::from_center_size(at, vec2(34.0, 34.0))),
                );
                if close.clicked() {
                    remove = Some(i);
                }
            }
        }
        if let Some(i) = remove {
            self.answers.remove(i);
            focus = Some(i - 1);
        }
        if count < ANSWERS_MAX {
            ui.add_space(GAP);
            let add = Button::new(texts::add_answer())
                .ghost()
                .small()
                .icon(Icon::Plus);
            if ui.add(add).clicked() {
                self.answers.push(String::new());
                focus = Some(count);
            }
        }
        if let Some(i) = focus {
            ui.memory_mut(|m| m.request_focus(field_id(("poll-answer", i))));
        }

        // Its 64 px hold the gaps around it.
        controls::switch_row(
            ui,
            "poll-multiple",
            texts::allow_multiple(),
            &mut self.multiple,
            false,
        );
        let c = Theme::of(ui.ctx()).c;
        text::label(ui, texts::duration(), text::UI, c.text);
        ui.add_space(space::S1_5);
        let options = [
            ("1", texts::duration_hour()),
            ("24", texts::duration_day()),
            ("72", texts::duration_three_days()),
            ("168", texts::duration_week()),
        ]
        .map(|(hours, label)| (hours.to_owned(), label.to_owned()));
        // The select's own response is not handed out; its id is the next
        // automatic one.
        let select = ui.next_auto_id();
        controls::select(ui, DURATION, &options, &mut self.hours);
        ui.ctx()
            .accesskit_node_builder(select, |node| node.set_label(texts::duration()));

        let Some(refused) = refused else { return };
        let message = match refused
            .fields
            .iter()
            .find(|(field, _)| *field != "question")
        {
            Some((field, code)) => rules::field_message(field, code),
            None if refused.fields.is_empty() => {
                rules::failure_message(&refused, chrono::Utc::now())
            }
            None => return,
        };
        ui.add_space(GAP);
        ui.add(
            FormError::new(&message)
                .on(c.elevated)
                .reference(rules::shown_reference(&refused)),
        );
    }
}

fn length(text: &str) -> usize {
    text.chars().count()
}

/// "Stimmen für …": who voted for an answer.
pub struct Voters {
    votes: Votes,
    text: String,
    /// The people the reader blocks are shown too.
    unfolded: bool,
}

/// Who voted for an answer, asked for again as votes come and go.
struct Votes {
    message: Uuid,
    answer: usize,
    /// The message's revision the list was asked for at: every vote is one.
    asked: Option<Option<i64>>,
    request: Option<Pending<Result<PollVoters, ApiError>>>,
    /// The last list that came, or why there is none.
    list: Option<Result<Vec<Author>, String>>,
}

impl Votes {
    fn new(message: Uuid, answer: usize) -> Self {
        Self {
            message,
            answer,
            asked: None,
            request: None,
            list: None,
        }
    }

    fn ask(&mut self, client: &Client) {
        let (http, message, answer) = (client.http().clone(), self.message, self.answer);
        self.request = Some(Pending::spawn(client, async move {
            http.poll_voters(message, answer).await
        }));
    }

    fn refresh(&mut self, client: &Client) {
        let revision = client.with_state(|s| s.find_message(self.message).map(|m| m.revision));
        if self.asked != Some(revision) {
            self.asked = Some(revision);
            self.ask(client);
        }
        match task::poll(&mut self.request) {
            Some(Ok(answer)) => self.list = Some(Ok(answer.voters)),
            // A list that is there stays.
            Some(Err(error)) if !matches!(self.list, Some(Ok(_))) => {
                let why = crate::toasts::error_text(&error).unwrap_or_default();
                self.list = Some(Err(format!("{} {why}", texts::voters_failed())));
            }
            Some(Err(_)) | None => {}
        }
    }
}

/// The tooltip of an answer: how many voted for it, and who once that is
/// known.
pub struct Peek {
    votes: Votes,
    /// The answer's share, and the frame the pointer was last on it.
    at: Rect,
    seen: u64,
}

impl Peek {
    /// The pointer rests on `answer` of `message`, whose share is `at`.
    pub fn at(open: &mut Option<Self>, message: Uuid, answer: usize, at: Rect, ctx: &Context) {
        let seen = ctx.cumulative_frame_nr();
        match open {
            Some(peek) if (peek.votes.message, peek.votes.answer) == (message, answer) => {
                (peek.at, peek.seen) = (at, seen);
            }
            _ => {
                *open = Some(Self {
                    votes: Votes::new(message, answer),
                    at,
                    seen,
                });
            }
        }
    }

    /// False once the pointer left, or the answer has no votes.
    fn show(&mut self, ctx: &Context, client: &Client) -> bool {
        if self.seen != ctx.cumulative_frame_nr() {
            return false;
        }
        let (message, answer) = (self.votes.message, self.votes.answer);
        let count = client.with_state(|s| {
            let poll = s.find_message(message)?.poll.as_ref()?;
            u64::try_from(poll.answers.get(answer)?.votes).ok()
        });
        let Some(count) = count.filter(|count| *count > 0) else {
            return false;
        };
        self.votes.refresh(client);
        let names = match &self.votes.list {
            Some(Ok(voters)) => client.with_state(|s| {
                let ids: Vec<Uuid> = voters.iter().map(|v| v.id).collect();
                // Someone blocked is one of the "weitere".
                let name = |id: Uuid| {
                    let voter = voters.iter().find(|v| v.id == id)?;
                    (!s.blocks_user(id)).then(|| voter.shown_name().to_owned())
                };
                let me = s.me().map_or(Uuid::nil(), |me| me.id);
                super::reactions::reactor_names(&ids, name, me)
            }),
            _ => String::new(),
        };
        Tooltip::new(&texts::votes(count))
            .detail((!names.is_empty()).then_some(names.as_str()))
            .show(ctx, self.at, tooltip::Side::Above);
        true
    }
}

impl Voters {
    pub fn new(message: Uuid, answer: usize, text: String) -> Self {
        Self {
            votes: Votes::new(message, answer),
            text,
            unfolded: false,
        }
    }

    /// False once it is closed, or the message was deleted.
    fn show(&mut self, ctx: &Context, client: &Client, images: &Images, channel: Uuid) -> bool {
        let message = self.votes.message;
        let deleted =
            client.with_state(|s| s.messages(channel).is_some_and(|h| h.was_deleted(message)));
        if deleted {
            return false;
        }
        self.votes.refresh(client);
        let mut retry = false;
        let title = texts::votes_for(&self.text);
        let output = Modal::new(("poll-voters", message, self.votes.answer), &title).show(
            ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let c = Theme::of(ui.ctx()).c;
                match &self.votes.list {
                    None => {
                        text::label(ui, common::loading(), text::BODY, c.muted);
                    }
                    Some(Err(message)) => {
                        let pending = self.votes.request.is_some();
                        retry = crate::widgets::load_error(ui, message.trim(), pending);
                    }
                    Some(Ok(voters)) => {
                        let (folded, shown): (Vec<_>, Vec<_>) =
                            client.with_state(|s| voters.iter().partition(|v| s.blocks_user(v.id)));
                        for voter in shown {
                            person(ui, client, images, channel, voter);
                        }
                        if self.unfolded {
                            for voter in folded {
                                person(ui, client, images, channel, voter);
                            }
                        } else if !folded.is_empty() {
                            self.unfolded = fold(ui, folded.len() as u64);
                        }
                    }
                }
            },
            None,
        );
        if retry {
            self.votes.ask(client);
        }
        !output.close_requested
    }
}

/// `.lr-poll-voters > li`: the avatar and the name.
fn person(ui: &mut Ui, client: &Client, images: &Images, channel: Uuid, voter: &Author) {
    let c = Theme::of(ui.ctx()).c;
    let size = AvatarSize::Sm;
    let width = ui.available_width();
    let name = Block::wrapped(
        ui,
        voter.shown_name(),
        text::BODY,
        c.text,
        width - size.px() - 10.0,
    );
    let height = name.height().max(size.px()) + 10.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, voter.shown_name());
    let avatar = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - size.px() / 2.0),
        vec2(size.px(), size.px()),
    );
    let picture = client.with_state(|s| {
        let shown = s.shown_author(channel, voter);
        shown.avatar_url.map(str::to_owned)
    });
    Avatar::new(Some(voter.id), &voter.name)
        .image(picture.as_deref(), images)
        .size(size)
        .paint(ui, avatar);
    let at = pos2(avatar.right() + 10.0, rect.center().y - name.height() / 2.0);
    name.paint(ui.painter(), at);
}

/// "2 blockierte Personen  Anzeigen"; true when they are to be shown.
fn fold(ui: &mut Ui, count: u64) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let style = text::UI.weight(400.0);
    let said = format!("{}  ", texts::folded(count));
    let note = Block::single(ui, &said, style, c.muted);
    let label = gelabber_i18n::blocks::folded_show();
    let show = Block::single(ui, label, style, c.text);
    let size = vec2(ui.available_width(), note.height() + 10.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, said.trim_end());
    let at = rect.min + vec2(0.0, 5.0);
    note.paint(ui.painter(), at);
    let link = Rect::from_min_size(at + vec2(note.width(), 0.0), show.size());
    let link_style = Link::new(label).style(style).color(c.text);
    ui.put(link, link_style).clicked()
}
