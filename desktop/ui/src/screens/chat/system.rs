//! The lines the server writes (GEL-90; components/SystemLine.tsx).

use std::collections::HashMap;

use egui::{Pos2, Sense, Ui};
use gelabber_client::{GroupLine, Message, Named};
use gelabber_i18n::polls as texts;

use super::time;
use crate::text::{self, Block, Rich, TextStyle};
use crate::theme::Theme;
use crate::widgets::tooltip::{Side, Tooltip};

const LINE: TextStyle = TextStyle::new(13.5, 400.0, 1.5);
const TIME: TextStyle = TextStyle::new(11.0, 400.0, 1.5);
/// The runs of the line that are more than text.
const NAME: usize = 1;
const LINK: usize = 3;
const WHEN: usize = 5;

/// `systemText`: the line in the reader's language. A kind this app does not
/// know says its `content`.
pub fn text(message: &Message) -> String {
    text_named(message, message.author.shown_name(), &HashMap::new())
}

/// [`text`], with the message's author called `author` and the people a
/// group's line names (GEL-311) called by `names` (by id) where it knows
/// them, else as they were called then.
fn text_named(message: &Message, author: &str, names: &HashMap<String, String>) -> String {
    let Some(system) = message.system.as_ref() else {
        return message.content.clone();
    };
    if let Some((question, winners)) = system.poll_ended() {
        return texts::ended_line(question, &winners);
    }
    if system.member_joined() {
        return gelabber_i18n::chat::system_member_joined(author);
    }
    let name = |who: &Named| {
        names
            .get(&who.id.to_string())
            .cloned()
            .unwrap_or_else(|| who.name.clone())
    };
    match system.group_line() {
        Some(GroupLine::Renamed { by, name: to }) => {
            gelabber_i18n::dms::system_group_renamed(&name(&by), to.as_deref())
        }
        Some(GroupLine::Added { by, users }) => {
            let users: Vec<String> = users.iter().map(name).collect();
            let users: Vec<&str> = users.iter().map(String::as_str).collect();
            gelabber_i18n::dms::system_group_added(&name(&by), &users)
        }
        Some(GroupLine::Left { user }) => gelabber_i18n::dms::system_group_left(&name(&user)),
        None => message.content.clone(),
    }
}

/// The laid-out line: the text, in which the name of who joined opens their
/// profile (GEL-138), the way to the poll, the time.
pub struct Line {
    block: Block,
    link: String,
    /// The line's text.
    said: String,
}

impl Line {
    pub fn layout(
        ui: &Ui,
        message: &Message,
        author: &str,
        names: &HashMap<String, String>,
        when: &str,
        width: f32,
    ) -> Self {
        let c = Theme::of(ui.ctx()).c;
        let poll = message.reply.as_ref().filter(|r| !r.deleted);
        // It stays in one piece at the end of a line.
        let link = poll.map_or(String::new(), |_| texts::show_poll().replace(' ', "\u{a0}"));
        let when = when.replace(' ', "\u{a0}");
        let said = text_named(message, author, names);
        let joined = message.system.as_ref().is_some_and(|s| s.member_joined());
        let (before, name, after) = match said.split_once(author) {
            Some((before, after)) if joined => (before, author, after),
            _ => (said.as_str(), "", ""),
        };
        let block = Rich::new(LINE)
            .push(before, LINE, c.muted)
            .push(name, LINE.weight(600.0), c.text)
            .push(&format!("{after} "), LINE, c.muted)
            .push(&link, LINE, c.accent_text)
            .push(if link.is_empty() { " " } else { "  " }, LINE, c.muted)
            .push(&when, TIME, c.muted)
            .wrap(width)
            .layout(ui);
        Self { block, link, said }
    }

    pub fn height(&self) -> f32 {
        self.block.height()
    }

    /// What a screen reader says for the message: the line and its time.
    pub fn spoken(&self, when: &str) -> String {
        format!("{}, {when}", self.said)
    }

    /// Where the name of who joined is, with the line painted at `at`.
    pub fn name_rect(&self, at: Pos2) -> Option<egui::Rect> {
        self.block
            .section_rect(at, NAME)
            .filter(|rect| rect.width() > 0.0)
    }

    /// The first line's, for the mark in the avatar's place.
    pub fn line_height(&self) -> f32 {
        LINE.line_px()
    }

    /// Paints the line at `at`; whether the link was clicked.
    pub fn paint(
        &self,
        ui: &mut Ui,
        message: &Message,
        at: Pos2,
        id: egui::Id,
        selected: &mut Option<egui::Response>,
    ) -> bool {
        let line = self.block.select(ui, id.with("line"), at);
        self.block.paint_selectable(ui, &line, at);
        text::join(selected, line);
        if let Some(rect) = self.block.section_rect(at, WHEN) {
            let when = ui.interact(rect, id.with("time"), Sense::hover());
            Tooltip::new(&time::format_full(message.created_at)).on_hover(&when, Side::Above);
        }
        if self.link.is_empty() {
            return false;
        }
        let Some(rect) = self.block.section_rect(at, LINK) else {
            return false;
        };
        crate::widgets::Link::interact(ui, rect, id.with("show-poll"), texts::show_poll()).clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: &str, params: serde_json::Value) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(9), "channel_id": uuid::Uuid::from_u128(8),
            "author": {"id": uuid::Uuid::from_u128(1), "name": "Anna", "avatar_url": null},
            "content": "plain", "created_at": "2026-12-01T00:00:00Z", "edited_at": null,
            "revision": 0, "created_order": 1,
            "system": {"kind": kind, "params": params},
        }))
        .unwrap()
    }

    fn who(n: u128, name: &str) -> serde_json::Value {
        serde_json::json!({"id": uuid::Uuid::from_u128(n), "name": name})
    }

    /// GEL-311: a group's lines in German and English, with the names a
    /// reader knows now before those kept in the line.
    #[test]
    fn a_groups_lines_say_who_renamed_added_and_left() {
        let renamed = line(
            "group_renamed",
            serde_json::json!({"by": who(1, "Anna"), "name": "Wanderfreunde"}),
        );
        let removed = line(
            "group_renamed",
            serde_json::json!({"by": who(1, "Anna"), "name": null}),
        );
        let added = line(
            "group_added",
            serde_json::json!({"by": who(1, "Anna"), "users": [who(2, "Ben"), who(3, "Cem")]}),
        );
        let left = line("group_left", serde_json::json!({"user": who(2, "Ben")}));
        let now = HashMap::from([(uuid::Uuid::from_u128(2).to_string(), "Benni".to_owned())]);
        {
            let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
            assert_eq!(
                text(&renamed),
                "Anna hat die Gruppe in „Wanderfreunde“ umbenannt."
            );
            assert_eq!(text(&removed), "Anna hat den Gruppennamen entfernt.");
            assert_eq!(text(&added), "Anna hat Ben und Cem hinzugefügt.");
            assert_eq!(text(&left), "Ben hat die Gruppe verlassen.");
            assert_eq!(
                text_named(&left, "Anna", &now),
                "Benni hat die Gruppe verlassen."
            );
        }
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(text(&renamed), "Anna renamed the group to “Wanderfreunde”.");
        assert_eq!(text(&removed), "Anna removed the group name.");
        assert_eq!(text(&added), "Anna added Ben and Cem.");
        assert_eq!(
            text_named(&added, "Anna", &now),
            "Anna added Benni and Cem."
        );
        assert_eq!(text(&left), "Ben left the group.");
        // A line whose params do not read says its content.
        assert_eq!(text(&line("group_left", serde_json::json!({}))), "plain");
    }
}
