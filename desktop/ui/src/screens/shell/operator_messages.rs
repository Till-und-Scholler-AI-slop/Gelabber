//! The official messages from the operators (GEL-191): their entry pinned
//! at the top of Direct messages and their read-only conversation
//! "{instance} (Operator)" at `/d/operator`. Only this module draws the
//! "Offiziell" badge and the entry, and only from
//! `State::operator_messages`, which no account can write: nothing a
//! normal DM renders can look like them.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{OperatorContact, OperatorMessage, OperatorMessages};
use gelabber_i18n::dms as texts;

use super::common::{self, line, paint_mid};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::route::Route;
use crate::screens::chat::content::{self, ContentAction, Mentions};
use crate::screens::chat::time;
use crate::screens::settings::prefs;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, over};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Button, count_badge, hairline_h};

/// The DM list's slot and row (dm_sidebar.rs).
const SLOT: f32 = 48.0;
const ROW: f32 = 44.0;
/// A message row (chat/row.rs): its inline padding, the sender's mark,
/// the gap to the text column.
const PAD_X: f32 = 20.0;
const MARK: f32 = 36.0;
const GAP: f32 = 12.0;
const NAME: TextStyle = TextStyle::new(14.0, 650.0, 1.5);
const TIME: TextStyle = TextStyle::new(11.0, 400.0, 1.5);
/// The conversation header's title (chat/header.rs).
const TITLE: TextStyle = TextStyle::new(15.0, 650.0, 1.5).tracking(-0.1 / 15.0);
const HEADER: f32 = 52.0;

/// Whether there is anything to pin: at least one message.
fn listed(state: &gelabber_client::State) -> Option<&OperatorMessages> {
    state
        .operator_messages
        .as_ref()
        .filter(|m| !m.messages.is_empty())
}

/// The entry at the top of the DM list, under "Freunde" and "Anfragen",
/// when the account has official messages; returns where the list of
/// conversations starts (`top` without one).
pub fn entry(ui: &mut Ui, app: &mut AppCtx, sidebar: Rect, top: f32) -> f32 {
    let Some((instance, unread)) = app
        .client
        .with_state(|s| listed(s).map(|m| (m.instance.clone(), s.operator_badge())))
    else {
        return top;
    };
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let row = Rect::from_min_size(
        pos2(sidebar.left() + 8.0, top + 8.0),
        vec2(sidebar.width() - 1.0 - 16.0, ROW),
    );
    let title = texts::operator_title(&instance);
    let active = *app.nav.route() == Route::OperatorMessages;
    let response = common::click(ui, row, Id::unique("dm-operator-row"));
    let lit = response.hovered();
    let fill = if lit {
        c.hover
    } else if active {
        c.selected
    } else {
        Color32::TRANSPARENT
    };
    common::fill(ui.painter(), row, theme.radius.md, fill);
    let under = if fill == Color32::TRANSPARENT {
        c.panel
    } else {
        fill
    };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Link,
            true,
            common::with_unread(&format!("{title}, {}", texts::operator_official()), unread),
        )
    });
    let is_unread = unread.count > 0;
    if is_unread {
        common::edge_bar(ui.painter(), &theme, row.left() - 8.0, row.center().y);
    }
    let mark = Rect::from_min_size(
        pos2(row.left() + 10.0, row.center().y - 16.0),
        Vec2::splat(32.0),
    );
    paint_mark(ui, mark);
    let mut right = row.right() - 10.0;
    if is_unread {
        let r = count_badge(
            ui.painter(),
            ui,
            pos2(right, row.center().y + 9.0),
            unread.count.min(i64::from(u32::MAX)) as u32,
            None,
        );
        right = r.left() - 8.0;
    }
    let color = if lit || active || is_unread {
        c.text
    } else {
        c.muted
    };
    let style = if is_unread {
        text::BODY.weight(600.0)
    } else {
        text::BODY
    };
    // Two lines, unlike a person's row: the name, and the badge under it.
    let left = mark.right() + 10.0;
    paint_title(
        ui,
        &instance,
        style,
        color,
        pos2(left, row.center().y - 9.0),
        right - left,
    );
    official_badge(ui, pos2(left, row.center().y + 10.0), 16.0, under);
    common::focus_visible(ui, &response, row, theme.radius.md);
    if response.clicked() {
        app.nav.navigate(&Route::OperatorMessages.path());
    }
    top + SLOT
}

/// The sender's mark: a check on the accent, never a person's picture.
pub(crate) fn paint_mark(ui: &Ui, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let rect = crate::widgets::snap(ui.ctx(), rect);
    let round = corner(rect.width() / 2.0);
    theme
        .accent_fill()
        .paint(ui.painter(), rect, round, egui::Stroke::NONE);
    let size = (rect.width() * 0.5).round();
    icons::paint(
        ui.painter(),
        Icon::Check,
        rect.center() - Vec2::splat(size / 2.0),
        size,
        theme.c.accent_ink,
    );
}

/// "{instance} (Operator)" on one line centred on `left_mid`'s y, at most
/// `max` wide: a long instance name gives way, "(Operator)" always shows.
fn paint_title(
    ui: &Ui,
    instance: &str,
    style: TextStyle,
    color: Color32,
    left_mid: egui::Pos2,
    max: f32,
) {
    let full = line(
        ui,
        &texts::operator_title(instance),
        style,
        color,
        f32::INFINITY,
    );
    if full.width() <= max {
        paint_mid(ui.painter(), &full, left_mid.x, left_mid.y);
        return;
    }
    let suffix = Block::single(ui, &format!(" {}", texts::operator_suffix()), style, color);
    let name = line(ui, instance, style, color, max - suffix.width());
    paint_mid(ui.painter(), &name, left_mid.x, left_mid.y);
    paint_mid(ui.painter(), &suffix, left_mid.x + name.width(), left_mid.y);
}

/// "OFFIZIELL" as an accent `.ui-badge` `height` high, starting at
/// `left_mid`'s x and centred on its y; returns where it lies.
fn official_badge(ui: &Ui, left_mid: egui::Pos2, height: f32, under: Color32) -> Rect {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = texts::operator_official().to_uppercase();
    let block = Block::single(ui, &label, text::CAPS, c.accent_text);
    let rect = Rect::from_min_size(
        pos2(left_mid.x, left_mid.y - height / 2.0),
        vec2(block.width() + 12.0, height),
    );
    ui.painter()
        .rect_filled(rect, corner(theme.radius.xs), over(under, c.accent, 0.16));
    block.paint(
        ui.painter(),
        pos2(rect.left() + 6.0, rect.center().y - block.height() / 2.0),
    );
    rect
}

/// What the page keeps between frames: the spoilers revealed, by message,
/// and when it last asked for the read mark, with the newest message then.
#[derive(Clone, Default)]
struct PageState {
    revealed: HashMap<uuid::Uuid, HashSet<usize>>,
    asked: Option<(Option<uuid::Uuid>, f64)>,
}

/// A read mark that did not take is asked for again after this long, or
/// at once for a newer message.
const ASK_AGAIN: f64 = 10.0;

fn page_id() -> Id {
    Id::unique("gelabber-operator-messages")
}

/// `/d/operator`: the header with the badge, the messages oldest first,
/// and in the composer's place the note that replies are not possible
/// here, with the way to the operators where one is configured. Showing
/// it in a window in front marks the messages read.
pub fn page(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    crate::gradient::paint_page(ui.painter(), rect);
    let (messages, unread) = app.client.with_state(|s| {
        (
            s.operator_messages.clone(),
            s.operator_messages
                .as_ref()
                .is_some_and(|m| m.unread > 0 || m.messages.iter().any(|message| !message.read)),
        )
    });
    let mut state: PageState = ui.ctx().data(|d| d.get_temp(page_id())).unwrap_or_default();
    let (focused, now) = ui.ctx().input(|i| (i.focused, i.time));
    let newest = messages
        .as_ref()
        .and_then(|m| m.messages.last())
        .map(|m| m.id);
    let due = state
        .asked
        .is_none_or(|(asked, at)| asked != newest || now - at >= ASK_AGAIN);
    if unread && focused && due {
        state.asked = Some((newest, now));
        app.client.read_operator_messages();
    }
    let host = crate::platform::title::instance_host(app.client.http().base()).unwrap_or_default();
    let instance = messages.as_ref().map_or(host, |m| m.instance.clone());
    let title = texts::operator_title(&instance);
    header(ui, rect, &title);

    let contact = messages.as_ref().and_then(OperatorMessages::contact);
    let bar = bar_height(ui, rect.width(), contact.as_ref());
    let body = Rect::from_min_max(
        pos2(rect.left(), rect.top() + HEADER),
        pos2(rect.right(), rect.bottom() - bar),
    );
    let list = messages.map(|m| m.messages).unwrap_or_default();
    let mut actions = Vec::new();
    let mut child = ui.new_child(UiBuilder::new().max_rect(body));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt(Id::unique("operator-messages-scroll"))
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(&mut child, |ui| {
            ui.add_space(16.0);
            if list.is_empty() {
                let empty = Block::wrapped(
                    ui,
                    texts::operator_empty(),
                    text::BODY.line_height(1.6),
                    c.muted,
                    body.width() - 2.0 * PAD_X,
                );
                let (r, _) = ui
                    .allocate_exact_size(vec2(body.width(), empty.height() + 16.0), Sense::hover());
                empty.paint(ui.painter(), pos2(r.left() + PAD_X, r.top()));
                let read = ui.interact(r, Id::unique("operator-messages-empty"), Sense::hover());
                crate::widgets::announce(&read, egui::Role::Label, texts::operator_empty());
            }
            for message in &list {
                let revealed = state.revealed.entry(message.id).or_default();
                if let Some(action) = row(ui, message, &title, body.width(), revealed) {
                    actions.push((message.id, action));
                }
            }
            ui.add_space(12.0);
        });
    for (id, action) in actions {
        match action {
            ContentAction::OpenLink(href) => {
                let base = app.client.http().base();
                match crate::links::in_app(base, &href) {
                    Some(path) => app.nav.navigate(&path),
                    None => crate::screens::shell::overlays::open_link(ui.ctx(), base, &href),
                }
            }
            ContentAction::RevealSpoiler(n) => {
                state.revealed.entry(id).or_default().insert(n);
            }
            ContentAction::CopyCode(_, text) => {
                crate::screens::chat::clipboard::copy(ui.ctx(), &text);
            }
            // No server, no roles, channels or people.
            ContentAction::RoleCard(..)
            | ContentAction::OpenChannel(..)
            | ContentAction::Person { .. } => {}
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(page_id(), state));
    let bar_rect = Rect::from_min_max(pos2(rect.left(), rect.bottom() - bar), rect.max);
    reply_bar(ui, bar_rect, contact.as_ref());
}

/// The conversation's header: its name and the badge, nothing to search,
/// mute or open.
fn header(ui: &Ui, page: Rect, title: &str) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let bar = Rect::from_min_size(page.min, vec2(page.width(), HEADER));
    let painter = ui.painter_at(bar);
    crate::gradient::paint_page(&painter, bar);
    crate::widgets::rule_h(&painter, c.border, bar.x_range(), bar.bottom() - 1.0);
    let mid = bar.top() + (HEADER - 1.0) / 2.0;
    let left = bar.left() + crate::screens::layout::HEADER_LEAD + 20.0;
    // Room for the badge after the name.
    let badge_w = Block::single(
        ui,
        &texts::operator_official().to_uppercase(),
        text::CAPS,
        c.text,
    )
    .width()
        + 12.0;
    let name = line(
        ui,
        title,
        TITLE,
        c.text,
        bar.right() - 20.0 - badge_w - 8.0 - left,
    );
    paint_mid(&painter, &name, left, mid);
    let badge = official_badge(ui, pos2(left + name.width() + 8.0, mid), 20.0, c.bg);
    let response = ui.interact(
        Rect::from_min_max(pos2(left, bar.top()), pos2(badge.right(), bar.bottom())),
        Id::unique("operator-messages-title"),
        Sense::hover(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Heading,
            true,
            format!("{title}, {}", texts::operator_official()),
        )
    });
}

/// One message as a chat row draws a group's first one: the mark, the
/// conversation's name and the time, then the text with its Markdown.
fn row(
    ui: &mut Ui,
    message: &OperatorMessage,
    title: &str,
    width: f32,
    revealed: &HashSet<usize>,
) -> Option<ContentAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let column = (width - PAD_X - MARK - GAP - PAD_X).max(40.0);
    let names = HashMap::new();
    let roles = HashMap::new();
    let channels = HashMap::new();
    let mentions = Mentions {
        names: &names,
        roles: &roles,
        channels: &channels,
        me: None,
        everyone: false,
        mentions: &[],
        mention_roles: &[],
        replied: None,
        own: None,
        spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(false),
    };
    let laid = content::layout(ui, &message.content, column, &mentions, revealed, None);
    let name = line(ui, title, NAME, c.text, column);
    let when = Block::single(
        ui,
        &time::format_when(message.created_at, Utc::now()),
        TIME,
        c.muted,
    );
    let column_h = 21.0 + laid.margin_top + laid.height + laid.margin_bottom;
    let height = 6.0 + column_h.max(2.0 + MARK) + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let top = rect.top() + 6.0;
    paint_mark(
        ui,
        Rect::from_min_size(pos2(rect.left() + PAD_X, top + 2.0), Vec2::splat(MARK)),
    );
    let x = rect.left() + PAD_X + MARK + GAP;
    name.paint(ui.painter(), pos2(x, top));
    let time_rect = Rect::from_min_size(pos2(x + name.width() + 8.0, top + 4.0), when.size());
    when.paint(ui.painter(), time_rect.min);
    let hover = ui.interact(
        time_rect,
        Id::unique(("operator-message-time", message.id)),
        Sense::hover(),
    );
    Tooltip::new(&time::format_full(message.created_at)).on_hover(&hover, Side::Above);
    let painted = laid.paint(
        ui,
        pos2(x, top + 21.0 + laid.margin_top),
        Id::unique(("operator-message", message.id)),
        true,
        None,
    );
    painted.action
}

/// The bar in the composer's place: the note, and beside it "Per E-Mail
/// antworten" or "Betreiber kontaktieren" where the operators gave a way.
const BAR_PAD: Vec2 = vec2(16.0, 12.0);

fn contact_button(contact: Option<&OperatorContact>) -> Option<(Button<'static>, &str)> {
    match contact? {
        OperatorContact::Mail(url) => Some((
            Button::new(texts::operator_reply_mail()).icon(Icon::Send),
            url.as_str(),
        )),
        OperatorContact::Page(url) => Some((
            Button::new(texts::operator_contact()).external(),
            url.as_str(),
        )),
    }
}

fn note(ui: &Ui, width: f32) -> Block {
    let theme = Theme::of(ui.ctx());
    Block::wrapped(
        ui,
        texts::operator_note(),
        text::BODY.line_height(1.5),
        theme.c.muted,
        width.max(80.0),
    )
}

/// The note's room beside the button, inside the bar.
fn note_width(ui: &Ui, width: f32, contact: Option<&OperatorContact>) -> f32 {
    let button = contact_button(contact).map_or(0.0, |(b, _)| b.natural_width(ui) + 16.0);
    width - 2.0 * BAR_PAD.x - button
}

fn bar_height(ui: &Ui, width: f32, contact: Option<&OperatorContact>) -> f32 {
    let note = note(ui, note_width(ui, width, contact));
    let inner = if contact.is_some() {
        note.height().max(36.0)
    } else {
        note.height()
    };
    inner + 2.0 * BAR_PAD.y + 1.0
}

fn reply_bar(ui: &mut Ui, rect: Rect, contact: Option<&OperatorContact>) {
    let theme = Theme::of(ui.ctx());
    crate::gradient::paint_page(ui.painter(), rect);
    hairline_h(ui.painter(), &theme, rect.x_range(), rect.top());
    let inner = Rect::from_min_max(rect.min + vec2(0.0, 1.0), rect.max).shrink2(BAR_PAD);
    let note = note(ui, note_width(ui, rect.width(), contact));
    let at = pos2(inner.left(), inner.center().y - note.height() / 2.0);
    note.paint(ui.painter(), at);
    let read = ui.interact(
        Rect::from_min_size(at, note.size()),
        Id::unique("operator-messages-note"),
        Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Label, texts::operator_note());
    let Some((button, url)) = contact_button(contact) else {
        return;
    };
    let w = button.natural_width(ui);
    let at = Rect::from_min_size(
        pos2(inner.right() - w, inner.center().y - 18.0),
        vec2(w, 36.0),
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    if child.put(at, button).clicked() {
        crate::platform::open_link(ui.ctx(), url);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, click_role, launcher, wait_for, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const TITLE: &str = "gelabber.example.org (Operator)";

    /// `GET /me/operator-messages` with `messages`, one of them unread.
    fn answer(contact: Value, messages: Value) -> Value {
        json!({"instance": "gelabber.example.org", "contact": contact, "unread": 1,
               "messages": messages})
    }

    fn two() -> Value {
        json!([
            {"id": "00000000-0000-4000-8000-0000000000e1", "content": "Willkommen bei uns.",
             "created_at": "2026-12-10T09:00:00Z", "read": true},
            {"id": "00000000-0000-4000-8000-0000000000e2",
             "content": "Dein Server wurde **ausgeblendet**.",
             "created_at": "2026-12-16T10:00:00Z", "read": false},
        ])
    }

    /// A stand-in API that answers the official messages with `answer`
    /// and takes their read mark.
    fn api(answer: Value) -> FakeApi {
        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/me/operator-messages") => Some(Reply::json(answer.clone())),
            ("PUT", "/me/operator-messages/read") => Some(Reply::status(204, Value::Null)),
            _ => workspace(method, path),
        })
    }

    /// Waits for the page's heading: the name with the badge.
    fn wait_for_heading(h: &mut egui_kittest::Harness<'_, crate::Launcher>) {
        let heading = format!("{TITLE}, Offiziell");
        wait_for(h, "the heading", |h| {
            h.query_by_role_and_label(Role::Heading, &heading).is_some()
        });
    }

    /// The entry: its name, the badge and the unread count.
    fn entry_label(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Option<String> {
        h.query_all(egui_kittest::kittest::By::new().role(Role::Link))
            .filter_map(|n| n.accesskit_node().label())
            .find(|l| l.starts_with(TITLE))
    }

    /// Pinned above the conversations with the badge and its unread count
    /// while the account has official messages; none without.
    #[test]
    fn the_entry_is_pinned_only_with_messages() {
        for (config, answer) in [
            ("operator-entry", answer(Value::Null, two())),
            ("operator-entry-empty", answer(Value::Null, json!([]))),
        ] {
            let _config = TempConfig::new(config);
            let listed = answer["messages"] != json!([]);
            let api = api(answer);
            let mut h = launcher(&api, "/d");
            wait_for(&mut h, "the read", |_| api.saw("GET /me/operator-messages"));
            wait_until_idle(&mut h);
            let Some(label) = entry_label(&h) else {
                assert!(!listed, "{config}: no entry");
                continue;
            };
            assert!(listed, "{config}: {label}");
            // The badge and the unread count (`chat::unread_notifications`).
            assert_eq!(
                label,
                format!(
                    "{TITLE}, Offiziell, {}",
                    gelabber_i18n::chat::unread_notifications(1)
                )
            );
            let entry = h.get_by_label(&label).rect();
            let requests = h.get_by_label("Anfragen").rect();
            // Under "Freunde" and "Anfragen", above the conversations.
            assert!(entry.top() > requests.bottom(), "{entry:?} {requests:?}");
        }
    }

    /// The page: the name with the badge, the messages in Markdown oldest
    /// first, the note in place of a composer and "Per E-Mail antworten"
    /// to the operators' address; opening it marks them read.
    #[test]
    fn the_page_is_read_only_and_replies_by_mail() {
        let _config = TempConfig::new("operator-page-mail");
        let api = api(answer(json!("mailto:betrieb@example.org"), two()));
        let mut h = launcher(&api, "/d/operator");
        wait_for_heading(&mut h);
        wait_for(&mut h, "the read mark", |_| {
            api.saw("PUT /me/operator-messages/read")
        });
        wait_for(&mut h, "no unread count", |h| {
            entry_label(h).as_deref() == Some(&format!("{TITLE}, Offiziell"))
        });
        let welcome = h.get_by_label_contains("Willkommen bei uns.").rect();
        let hidden = h
            .get_by_label_contains("Dein Server wurde ausgeblendet.")
            .rect();
        assert!(welcome.top() < hidden.top(), "oldest first");
        assert!(
            h.query_by_label_contains("Antworten ist hier nicht möglich.")
                .is_some()
        );
        // Nothing to type into.
        assert!(
            h.query_all(egui_kittest::kittest::By::new())
                .all(|n| !matches!(
                    n.accesskit_node().role(),
                    Role::TextInput | Role::MultilineTextInput
                )),
            "a field on a read-only page"
        );
        assert!(h.query_by_label("Betreiber kontaktieren").is_none());
        let recording = crate::platform::open_testing::Recording::start();
        click_role(&mut h, Role::Button, "Per E-Mail antworten");
        assert_eq!(recording.opened(), ["mailto:betrieb@example.org"]);
    }

    /// A contact page is "Betreiber kontaktieren"; without a contact there
    /// is no way to answer, only the note.
    #[test]
    fn the_page_offers_only_the_contact_it_has() {
        for (config, contact, shown) in [
            (
                "operator-page-web",
                json!("https://example.org/kontakt"),
                Some("Betreiber kontaktieren"),
            ),
            ("operator-page-none", Value::Null, None),
        ] {
            let _config = TempConfig::new(config);
            let api = api(answer(contact, two()));
            let mut h = launcher(&api, "/d/operator");
            wait_for_heading(&mut h);
            wait_until_idle(&mut h);
            assert!(
                h.query_by_label("Per E-Mail antworten").is_none(),
                "{config}"
            );
            assert_eq!(
                h.query_by_label("Betreiber kontaktieren").is_some(),
                shown.is_some(),
                "{config}"
            );
        }
    }

    /// A new official message while elsewhere pops up like a direct
    /// message's, and the popup opens their conversation.
    #[test]
    fn a_new_message_pops_up_and_opens_the_conversation() {
        let _config = TempConfig::new("operator-popup");
        let current = Arc::new(Mutex::new(answer(Value::Null, json!([]))));
        let served = current.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
            ("GET", "/me/operator-messages") => Some(Reply::json(served.lock().clone())),
            ("PUT", "/me/operator-messages/read") => Some(Reply::status(204, Value::Null)),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, "/d");
        // `push` reaches open sockets only: a frame pushed before the socket
        // is up is lost. The popup's title has the instance's name from the
        // read; one that comes before it is titled with the host.
        crate::app::testkit::wait_until(&mut h, "the read and the socket", |h| {
            let app = h.state_mut().app();
            app.is_some_and(|app| app.client().with_state(|s| s.operator_messages.is_some()))
                && !api.gateway.sent_by_app().is_empty()
        });
        *current.lock() = answer(Value::Null, two());
        api.gateway.push(json!({"op": "om", "m": {
            "id": "00000000-0000-4000-8000-0000000000e2",
            "content": "Dein Server wurde **ausgeblendet**.",
            "created_at": "2026-12-16T10:00:00Z",
        }}));
        let popup = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all(egui_kittest::kittest::By::new().role(Role::Button))
                .filter_map(|n| n.accesskit_node().label())
                .find(|l| l.contains(TITLE) && l.contains("Dein Server wurde ausgeblendet."))
        };
        wait_for(&mut h, "the popup", |h| popup(h).is_some());
        let label = popup(&h).unwrap();
        click_role(&mut h, Role::Button, &label);
        crate::app::testkit::wait_for_path(&mut h, "/d/operator");
    }
}
