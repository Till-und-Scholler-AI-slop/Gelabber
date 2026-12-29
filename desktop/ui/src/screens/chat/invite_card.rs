//! The card under a message for each invite link of this instance in its
//! text (GEL-310): the server's picture, name and members and "Beitreten",
//! or "Öffnen" for its members. Where new members need approval (GEL-153)
//! the button leads to the invite page and says how the request stands. The
//! preview is the invite page's (`GET /api/invites/{code}`), asked once per
//! code, and again once a request changed or while the server gives none.

use std::collections::HashMap;
use std::time::Duration;

use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::{ApiError, Client, InvitePreview, RequestState, Server};
use gelabber_i18n::{auth, chat as texts, common, discovery};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::{retry_wait, unanswered};
use crate::images::{ImageState, Images};
use crate::initials::{initials, tile_tone};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::Button;

/// Cards per message at most.
pub const MAX: usize = 3;
/// A card's height, the same in every state so the row does not jump.
pub const HEIGHT: f32 = 64.0;
/// A card's widest.
const WIDTH: f32 = 432.0;
const TILE: f32 = 40.0;

/// The distinct invite codes of this instance that `content` links to, in
/// order, at most [`MAX`].
pub fn codes(base: &url::Url, content: &str) -> Vec<String> {
    if !content.contains("/invite/") {
        return Vec::new();
    }
    let mut codes: Vec<String> = Vec::new();
    for href in super::markdown::links(content) {
        if let Some(code) = crate::links::invite_code(base, &href)
            && !codes.contains(&code)
        {
            codes.push(code);
            if codes.len() == MAX {
                break;
            }
        }
    }
    codes
}

/// What a card shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Loading,
    Server {
        id: Uuid,
        name: String,
        icon_url: Option<String>,
        members: i64,
        way: Way,
    },
    /// `not_found`, `invite_invalid`, `server_blocked`.
    Invalid,
    /// With the ban's reason, if it has one (GEL-118).
    Banned {
        reason: Option<String>,
    },
    /// Any other failure: a quiet line.
    Failed,
}

/// What a card's button offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// A member: "Öffnen".
    Open,
    Join {
        joining: bool,
    },
    /// The link leads to a request: the account's own, if there is one.
    Request(Option<RequestState>),
}

impl Way {
    fn label(self) -> &'static str {
        match self {
            Self::Open => texts::invite_card_open(),
            Self::Join { .. } => auth::invite_join(),
            Self::Request(None) => discovery::actions_request(),
            Self::Request(Some(RequestState::Pending)) => discovery::actions_requested(),
            Self::Request(Some(RequestState::Declined)) => discovery::actions_declined(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub code: String,
    pub shown: Shown,
}

/// What a card's button asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum InviteAction {
    Join(String),
    /// The link's page has the form, or how the request stands.
    Request(String),
    Open(Uuid),
}

/// A join that ended: the server to open, or why not.
pub enum Joined {
    Open(Uuid),
    Refused(String),
}

#[derive(Default)]
struct Entry {
    load: Option<Pending<Result<InvitePreview, ApiError>>>,
    preview: Option<Result<InvitePreview, ApiError>>,
    /// Asked again on the next frame; what is there shows until then.
    stale: bool,
    /// Previews in a row the server did not answer.
    failures: usize,
    /// When a preview it did not answer is asked for again.
    retry_at: Option<f64>,
    join: Option<Pending<Result<Server, ApiError>>>,
}

impl Entry {
    fn shown(&self) -> Shown {
        match &self.preview {
            None => Shown::Loading,
            Some(Ok(p)) => Shown::Server {
                id: p.server.id,
                name: p.server.name.clone(),
                icon_url: p.server.icon_url.clone(),
                members: p.server.member_count,
                way: match &p.approval {
                    _ if p.member => Way::Open,
                    Some(approval) => Way::Request(approval.request),
                    None => Way::Join {
                        joining: self.join.is_some(),
                    },
                },
            },
            Some(Err(e)) => dead(e).unwrap_or(Shown::Failed),
        }
    }
}

/// An answer that says the link itself is no good.
fn dead(error: &ApiError) -> Option<Shown> {
    match error.code() {
        "not_found" | "invite_invalid" | "server_blocked" => Some(Shown::Invalid),
        "banned" => Some(Shown::Banned {
            reason: error.ban_reason().map(str::to_owned),
        }),
        _ => None,
    }
}

/// The previews and joins per code, for every conversation of the account.
#[derive(Default)]
pub struct Invites {
    entries: Mutex<HashMap<String, Entry>>,
    /// The [`crate::screens::discover::requests_version`] last seen.
    requests: Mutex<u64>,
}

impl Invites {
    /// Links that lead to a request are asked for again once one changed.
    pub fn follow_requests(&self, version: u64) {
        if std::mem::replace(&mut *self.requests.lock(), version) == version {
            return;
        }
        for entry in self.entries.lock().values_mut() {
            entry.stale |= matches!(&entry.preview, Some(Ok(p)) if p.approval.is_some());
        }
    }

    /// Previews the server did not answer are asked for again on the
    /// session's backoff, by the next frame that shows their card.
    pub fn retry_failed(&self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        for entry in self.entries.lock().values_mut() {
            let failed = matches!(&entry.preview, Some(Err(e)) if unanswered(e));
            if !failed || entry.stale || entry.load.is_some() {
                continue;
            }
            let at = *entry.retry_at.get_or_insert_with(|| {
                entry.failures += 1;
                now + retry_wait(entry.failures)
            });
            if now >= at {
                entry.retry_at = None;
                entry.stale = true;
            }
            ctx.request_repaint_after(Duration::from_secs_f64((at - now).max(0.0)));
        }
    }

    /// The cards of `content`; a code seen for the first time is asked for.
    pub fn cards(&self, client: &Client, content: &str) -> Vec<Card> {
        let codes = codes(client.http().base(), content);
        if codes.is_empty() {
            return Vec::new();
        }
        let mut entries = self.entries.lock();
        codes
            .into_iter()
            .map(|code| {
                let entry = entries.entry(code.clone()).or_default();
                if (entry.preview.is_none() || entry.stale) && entry.load.is_none() {
                    entry.stale = false;
                    let http = client.http().clone();
                    let asked = code.clone();
                    entry.load = Some(Pending::spawn(client, async move {
                        http.invite_preview(&asked).await
                    }));
                }
                if let Some(result) = poll(&mut entry.load) {
                    // A failed refresh leaves what is shown.
                    let refreshing = matches!(entry.preview, Some(Ok(_)));
                    if !matches!(&result, Err(e) if refreshing && dead(e).is_none()) {
                        entry.preview = Some(result);
                    }
                }
                Card {
                    shown: entry.shown(),
                    code,
                }
            })
            .collect()
    }

    /// "Beitreten": once at a time per code.
    pub fn join(&self, client: &Client, code: &str) {
        let mut entries = self.entries.lock();
        let entry = entries.entry(code.to_owned()).or_default();
        if entry.join.is_none() {
            let http = client.http().clone();
            let code = code.to_owned();
            entry.join = Some(Pending::spawn(client, async move {
                http.join_invite(&code).await
            }));
        }
    }

    /// The joins that ended since the last call. A joined card offers
    /// "Öffnen" from then on; a link found dead says so.
    pub fn take_joined(&self) -> Vec<Joined> {
        let mut out = Vec::new();
        for entry in self.entries.lock().values_mut() {
            match poll(&mut entry.join) {
                Some(Ok(server)) => {
                    if let Some(Ok(preview)) = &mut entry.preview {
                        preview.member = true;
                    }
                    out.push(Joined::Open(server.id));
                }
                Some(Err(error)) => match dead(&error) {
                    Some(_) => entry.preview = Some(Err(error)),
                    None => {
                        // The approval was switched on since.
                        entry.stale = error.code() == "join_request_required";
                        out.push(Joined::Refused(crate::rules::failure_message(
                            &crate::rules::Failure::from_api(&error),
                            chrono::Utc::now(),
                        )));
                    }
                },
                None => {}
            }
        }
        out
    }
}

/// The gap between two cards.
const GAP: f32 = 6.0;

/// The cards' height, from the first one's top.
pub fn height(cards: &[Card]) -> f32 {
    let n = cards.len() as f32;
    n * HEIGHT + (n - 1.0).max(0.0) * GAP
}

/// Paints `cards` from `at` (the first card's top) in a column `column`
/// wide; what a button asked for.
pub fn paint(
    ui: &mut Ui,
    images: &Images,
    cards: &[Card],
    at: Pos2,
    column: f32,
    row: egui::Id,
) -> Option<InviteAction> {
    let mut action = None;
    let width = column.min(WIDTH);
    for (i, card) in cards.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(at.x, at.y + i as f32 * (HEIGHT + GAP)),
            vec2(width, HEIGHT),
        );
        if let Some(a) = paint_card(ui, images, card, rect, row.with(("invite", i))) {
            action = Some(a);
        }
    }
    action
}

fn paint_card(
    ui: &mut Ui,
    images: &Images,
    card: &Card,
    rect: Rect,
    id: egui::Id,
) -> Option<InviteAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect(
        rect,
        corner(theme.radius.md),
        c.panel,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let line = |ui: &Ui, text: &str, color: Color32, key: &str| {
        let block = Block::single(ui, text, text::UI, color);
        let at = pos2(inner.left(), rect.center().y - block.height() / 2.0);
        block.paint(ui.painter(), at);
        labelled(
            ui,
            Rect::from_min_size(at, block.size()),
            id.with(key),
            text,
        );
    };
    match &card.shown {
        Shown::Loading => line(ui, common::loading(), c.muted, "loading"),
        Shown::Invalid => line(ui, texts::invite_card_invalid(), c.text, "invalid"),
        Shown::Banned { reason } => {
            banned(ui, inner, rect, id, reason.as_deref());
        }
        Shown::Failed => line(ui, auth::invite_load_failed(), c.muted, "failed"),
        Shown::Server {
            id: server,
            name,
            icon_url,
            members,
            way,
        } => {
            let tile = Rect::from_min_size(
                pos2(inner.left(), rect.center().y - TILE / 2.0),
                Vec2::splat(TILE),
            );
            paint_tile(ui, images, tile, *server, name, icon_url.as_deref());
            let label = way.label();
            let button_w = Block::single(ui, label, text::UI, c.text).width() + 32.0;
            let button = Rect::from_min_size(
                pos2(inner.right() - button_w, rect.center().y - 16.0),
                vec2(button_w, 32.0),
            );
            let text_x = tile.right() + 12.0;
            let room = (button.left() - 12.0 - text_x).max(20.0);
            let mut job = text::job(name, text::UI.weight(600.0), c.text, Some(room));
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let title = Block::new(ui, job, text::UI.weight(600.0));
            let members = auth::invite_members((*members).max(0).unsigned_abs());
            let count = Block::single(ui, &members, text::META, c.muted);
            let top = rect.center().y - (title.height() + 2.0 + count.height()) / 2.0;
            title.paint(ui.painter(), pos2(text_x, top));
            labelled(
                ui,
                Rect::from_min_size(pos2(text_x, top), title.size()),
                id.with("name"),
                name,
            );
            let count_at = pos2(text_x, top + title.height() + 2.0);
            count.paint(ui.painter(), count_at);
            labelled(
                ui,
                Rect::from_min_size(count_at, count.size()),
                id.with("members"),
                &members,
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(button)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let mut b = Button::new(label).small();
            let joining = *way == Way::Join { joining: true };
            if matches!(way, Way::Join { .. } | Way::Request(None)) {
                b = b
                    .primary()
                    .pending(joining.then_some(auth::invite_joining()));
            }
            if child.add(b).clicked() && !joining {
                return Some(match way {
                    Way::Open => InviteAction::Open(*server),
                    Way::Join { .. } => InviteAction::Join(card.code.clone()),
                    Way::Request(_) => InviteAction::Request(card.code.clone()),
                });
            }
        }
    }
    None
}

/// "Kein Zutritt", the reason if there is one, and who can lift the ban,
/// each on one line, the stack centred in the card (GEL-118).
fn banned(ui: &Ui, inner: Rect, rect: Rect, id: egui::Id, reason: Option<&str>) {
    let c = Theme::of(ui.ctx()).c;
    let reason = reason.map(auth::measure_reason);
    let lines: Vec<(&str, text::TextStyle, Color32)> =
        std::iter::once((auth::invite_banned_title(), text::UI, c.text))
            .chain(reason.as_deref().map(|r| (r, text::META, c.muted)))
            .chain(std::iter::once((
                auth::invite_banned_lift(),
                text::META,
                c.muted,
            )))
            .collect();
    let blocks: Vec<Block> = lines
        .iter()
        .map(|(line, style, color)| {
            crate::screens::shell::common::line(ui, line, *style, *color, inner.width())
        })
        .collect();
    let total: f32 =
        blocks.iter().map(Block::height).sum::<f32>() + 2.0 * (blocks.len() - 1) as f32;
    let mut y = rect.center().y - total / 2.0;
    for (i, (block, (line, ..))) in blocks.iter().zip(&lines).enumerate() {
        let at = pos2(inner.left(), y);
        block.paint(ui.painter(), at);
        labelled(
            ui,
            Rect::from_min_size(at, block.size()),
            id.with(("banned", i)),
            line,
        );
        y += block.height() + 2.0;
    }
}

/// Text the accessibility tree reads where it is painted.
fn labelled(ui: &Ui, rect: Rect, id: egui::Id, text: &str) {
    ui.interact(rect, id, Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// The server's picture, or its initials on its tint.
fn paint_tile(ui: &Ui, images: &Images, tile: Rect, id: Uuid, name: &str, icon: Option<&str>) {
    let theme = Theme::of(ui.ctx());
    let radius = corner(theme.radius.md);
    if let Some(ImageState::Ready(texture)) = icon.map(|url| images.get(ui.ctx(), url)) {
        ui.painter().add(
            egui::epaint::RectShape::filled(tile, radius, Color32::WHITE).with_texture(
                texture.id(),
                crate::images::cover_uv(texture.resolution_vec2(), tile.size()),
            ),
        );
        return;
    }
    ui.painter()
        .rect_filled(tile, radius, theme.tile(tile_tone(&id.to_string())));
    let letters = Block::single(
        ui,
        &initials(name),
        text::TextStyle::new(15.0, 600.0, 1.0),
        theme.c.text,
    );
    letters.paint(ui.painter(), tile.center() - letters.size() / 2.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> url::Url {
        url::Url::parse("https://chat.example.org").expect("url")
    }

    /// The distinct invite links of this instance, at most three; code and
    /// other instances' invites show no card.
    #[test]
    fn a_message_shows_a_card_per_invite_of_this_instance() {
        let text = "Kommt rein: https://chat.example.org/invite/aaa und \
                    [nochmal](https://chat.example.org/invite/aaa), \
                    https://other.example.org/invite/zzz, `https://chat.example.org/invite/code` \
                    https://chat.example.org/invite/bbb https://chat.example.org/s/x \
                    ||https://chat.example.org/invite/ccc|| https://chat.example.org/invite/ddd";
        assert_eq!(codes(&base(), text), ["aaa", "bbb", "ddd"]);
        assert!(codes(&base(), "Keine Einladung").is_empty());
    }

    /// A card names the server, so an invite in a spoiler gets none, also
    /// inside other formatting (as `inviteCodesIn` on the web).
    #[test]
    fn an_invite_in_a_spoiler_shows_no_card() {
        for text in [
            "||https://chat.example.org/invite/aaa||",
            "**||[hier](https://chat.example.org/invite/aaa)||**",
            "> ||https://chat.example.org/invite/aaa||",
        ] {
            assert!(codes(&base(), text).is_empty(), "{text}");
        }
    }

    fn api(status: u16, code: &str) -> ApiError {
        ApiError::Api {
            status,
            code: code.into(),
            message: String::new(),
            fields: serde_json::Value::Null,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        }
    }

    #[test]
    fn a_dead_link_says_why() {
        for (code, shown) in [
            ("not_found", Shown::Invalid),
            ("invite_invalid", Shown::Invalid),
            ("server_blocked", Shown::Invalid),
            ("banned", Shown::Banned { reason: None }),
            ("internal", Shown::Failed),
        ] {
            let entry = Entry {
                preview: Some(Err(api(404, code))),
                ..Entry::default()
            };
            assert_eq!(entry.shown(), shown, "{code}");
        }
    }
}
