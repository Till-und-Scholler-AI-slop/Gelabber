//! Mentions in drafts (web/src/messages/mentions.ts): the composer shows
//! `@Name`, the wire carries `<@user-id>`, or `<@&role-id>` for a role
//! (GEL-107); the `@…` suggestions.

use std::collections::HashMap;

use egui::{Rect, Sense, pos2, vec2};
use gelabber_client::{Permission, RoleColor, ServerDetail, ServerRole};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};

/// One suggestion row (`.lr-mention-list li`).
pub const SUGGESTION: f32 = 33.0;

/// What an `@Name` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Person,
    /// A role of the server, in its colour (GEL-107).
    Role(RoleColor),
}

/// Someone or a role an `@Name` can name.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: Uuid,
    pub name: String,
    pub kind: Kind,
}

impl Member {
    pub fn person(id: Uuid, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            kind: Kind::Person,
        }
    }

    pub fn role(role: &ServerRole) -> Self {
        Self {
            id: role.id,
            name: role.name.clone(),
            kind: Kind::Role(role.color),
        }
    }

    /// What its token holds between `<@` and `>`: the id, `&` before a
    /// role's. Name maps (`names`) are keyed by it.
    pub fn key(&self) -> String {
        match self.kind {
            Kind::Person => self.id.to_string(),
            Kind::Role(_) => format!("&{}", self.id),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Suggestion {
    /// A person or a role.
    Named(Member),
    Everyone,
    Here,
}

impl Suggestion {
    pub fn word(&self) -> &str {
        match self {
            Self::Named(m) => &m.name,
            Self::Everyone => "everyone",
            Self::Here => "here",
        }
    }
}

/// Every name a server's tokens may carry, by [`Member::key`]: its
/// members' and its roles'.
pub fn server_names(detail: &ServerDetail) -> HashMap<String, String> {
    detail
        .members
        .iter()
        .map(|m| Member::person(m.user_id, m.name.clone()))
        .chain(detail.roles.iter().map(Member::role))
        .map(|m| (m.key(), m.name))
        .collect()
}

/// The roles whose `@Name` the suggestions offer (GEL-107): those this
/// account mentions with effect, the mentionable ones, or every role for
/// who may use `@everyone`.
pub fn offered_roles(detail: &ServerDetail) -> impl Iterator<Item = Member> + '_ {
    let all = detail.server.can(Permission::MentionEveryone);
    detail
        .roles
        .iter()
        .filter(move |r| all || r.mentionable)
        .map(Member::role)
}

/// `names` of `members`, by [`Member::key`].
pub fn names(members: &[Member]) -> HashMap<String, String> {
    members.iter().map(|m| (m.key(), m.name.clone())).collect()
}

/// The token whose body follows a `<@` at the start of `tail`: its
/// lower-cased key (see [`Member::key`]) and how many bytes of `tail` it
/// takes, the `>` included.
fn token(tail: &str) -> Option<(String, usize)> {
    let role = tail.starts_with('&');
    let at = usize::from(role);
    let id = Uuid::parse_str(tail.get(at..at + 36)?).ok()?;
    (tail.as_bytes().get(at + 36) == Some(&b'>')).then(|| {
        let key = if role {
            format!("&{id}")
        } else {
            id.to_string()
        };
        (key, at + 37)
    })
}

/// `content` with each token `name` gives a name for as `@Name`; the
/// others as `missing` returns.
fn replace_tokens(
    content: &str,
    name: impl Fn(&str) -> Option<String>,
    missing: impl Fn(&str, &str) -> String,
) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("<@") {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        if let Some((key, len)) = token(tail) {
            match name(&key) {
                Some(name) => {
                    out.push('@');
                    out.push_str(&name);
                }
                None => out.push_str(&missing(&key, &rest[start..start + 2 + len])),
            }
            rest = &tail[len..];
            continue;
        }
        out.push_str("<@");
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// `readableMentions`: text for a preview, a notification or a reply line,
/// every token as `@Name` by `names` ([`Member::key`]); a person nobody
/// knows as "@Unbekannt", a role as "@unbekannte Rolle".
pub fn readable(text: &str, names: &HashMap<String, String>) -> String {
    replace_tokens(
        text,
        |key| names.get(key).cloned(),
        |key, _| {
            let unknown = if key.starts_with('&') {
                texts::mention_unknown_role()
            } else {
                texts::mention_unknown()
            };
            format!("@{unknown}")
        },
    )
}

/// Text between backtick runs stays as typed: even entries are prose.
fn code_segments(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut prose = String::new();
    let mut rest = content;
    while let Some(start) = rest.find('`') {
        let fence_len = rest[start..].chars().take_while(|c| *c == '`').count();
        let fence = &rest[start..start + fence_len];
        match rest[start + fence_len..].find(fence) {
            None => {
                prose.push_str(&rest[..start + fence_len]);
                rest = &rest[start + fence_len..];
            }
            Some(end) => {
                let end = start + fence_len + end;
                out.push(std::mem::take(&mut prose) + &rest[..start]);
                out.push(rest[start..end + fence_len].to_owned());
                rest = &rest[end + fence_len..];
            }
        }
    }
    out.push(prose + rest);
    out
}

/// What the composer shows: `@Name` for every token of a known member
/// or role.
pub fn from_wire(content: &str, members: &[Member]) -> String {
    let names = names(members);
    replace_tokens(
        content,
        |key| names.get(key).cloned(),
        |_, token| token.to_owned(),
    )
}

fn mention_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// What is sent: every `@Name` of a member or role becomes its token,
/// longer names first; a name two of them share (two members, or a member
/// and a role) stays text unless picked.
pub fn to_wire(text: &str, members: &[Member], picked: &HashMap<String, Uuid>) -> String {
    let mut named: Vec<&Member> = members
        .iter()
        .filter(|m| !m.name.trim().is_empty())
        .filter(|m| {
            let lower = m.name.to_lowercase();
            lower != "everyone" && lower != "here"
        })
        .collect();
    if named.is_empty() || !text.contains('@') {
        return text.to_owned();
    }
    named.sort_by_key(|m| std::cmp::Reverse(m.name.chars().count()));
    let mut by_name: HashMap<&str, Option<&Member>> = HashMap::new();
    for m in &named {
        let entry = by_name.entry(m.name.as_str()).or_insert(Some(m));
        if entry.is_some_and(|e| e.id != m.id) {
            *entry = None;
        }
    }
    for (name, id) in picked {
        if let Some(m) = named.iter().find(|m| m.id == *id && m.name == *name) {
            by_name.insert(name.as_str(), Some(m));
        }
    }
    let mut out = String::new();
    for (index, segment) in code_segments(text).iter().enumerate() {
        if index % 2 == 1 {
            out.push_str(segment);
            continue;
        }
        let chars: Vec<char> = segment.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let lead_ok =
                i == 0 || !(chars[i - 1].is_alphanumeric() || "_@-".contains(chars[i - 1]));
            if chars[i] == '@' && lead_ok {
                let found = named.iter().find_map(|m| {
                    let name: Vec<char> = m.name.chars().collect();
                    let end = i + 1 + name.len();
                    (chars.get(i + 1..end) == Some(&name[..])
                        && chars.get(end).is_none_or(|c| !mention_char(*c)))
                    .then_some((m.name.as_str(), end))
                });
                if let Some((name, end)) = found
                    && let Some(Some(m)) = by_name.get(name)
                {
                    out.push_str(&format!("<@{}>", m.key()));
                    i = end;
                    continue;
                }
            }
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// The `@…` typed at the caret (char index): where it starts and the query.
pub fn mention_at(text: &str, caret: usize) -> Option<(usize, String)> {
    let before: Vec<char> = text.chars().take(caret).collect();
    let mut query = Vec::new();
    let mut i = before.len();
    while i > 0 {
        let c = before[i - 1];
        if c == '@' {
            break;
        }
        if c.is_whitespace() || query.len() >= 32 {
            return None;
        }
        query.push(c);
        i -= 1;
    }
    if i == 0 {
        return None;
    }
    let at = i - 1;
    if at > 0 && !(before[at - 1].is_whitespace() || before[at - 1] == '(') {
        return None;
    }
    query.reverse();
    Some((at, query.into_iter().collect()))
}

/// People starting with the query first, then containing it; then roles
/// the same way (GEL-107); then the keywords. `members` holds who may be
/// offered: the roles among them are those the author mentions with effect.
pub fn suggestions(
    query: &str,
    members: &[Member],
    me: Option<Uuid>,
    keywords: bool,
) -> Vec<Suggestion> {
    let q = query.to_lowercase();
    let others: Vec<&Member> = members.iter().filter(|m| Some(m.id) != me).collect();
    let mut out = Vec::new();
    for role in [false, true] {
        let kind: Vec<&Member> = others
            .iter()
            .copied()
            .filter(|m| matches!(m.kind, Kind::Role(_)) == role)
            .collect();
        let starts = |m: &&Member| m.name.to_lowercase().starts_with(&q);
        out.extend(
            kind.iter()
                .copied()
                .filter(starts)
                .cloned()
                .map(Suggestion::Named),
        );
        out.extend(
            kind.iter()
                .copied()
                .filter(|m| !starts(m) && m.name.to_lowercase().contains(&q))
                .cloned()
                .map(Suggestion::Named),
        );
    }
    if keywords {
        if "everyone".starts_with(&q) {
            out.push(Suggestion::Everyone);
        }
        if "here".starts_with(&q) {
            out.push(Suggestion::Here);
        }
    }
    out.truncate(8);
    out
}

/// The draft after picking `pick` for the `@…` at `start`, and the caret.
pub fn insert_mention(text: &str, start: usize, query: &str, pick: &Suggestion) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let end = (start + 1 + query.chars().count()).min(chars.len());
    let inserted = format!("@{} ", pick.word());
    let mut rest: String = chars[end..].iter().collect();
    if rest.starts_with(' ') {
        rest.remove(0);
    }
    let head: String = chars[..start].iter().collect();
    let caret = start + inserted.chars().count();
    (head + &inserted + &rest, caret)
}

/// The list's height for `n` suggestions with its 1px rule; 0 for none.
pub fn list_height(n: usize) -> f32 {
    if n == 0 {
        return 0.0;
    }
    (8.0 + n as f32 * SUGGESTION).min(240.0) + 1.0
}

/// What the list took this frame.
pub struct ListOutcome {
    pub pick: Option<Suggestion>,
    pub dismissed: bool,
}

/// Paints `list` into `rect` (`list_height` tall; rows 4px in, the rule on
/// its last pixel row), `*active` lit. With `keys`, takes ↑ ↓ (move,
/// wrapping), plain Enter and Tab (pick the active one) and Esc (dismiss)
/// from the input. A click picks; hovering sets `*active`.
pub fn show_list(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    list: &[Suggestion],
    active: &mut usize,
    keys: bool,
) -> ListOutcome {
    let mut out = ListOutcome {
        pick: None,
        dismissed: false,
    };
    if list.is_empty() {
        return out;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let current = (*active).min(list.len() - 1);
    for (i, s) in list.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(rect.left() + 4.0, rect.top() + 4.0 + i as f32 * SUGGESTION),
            vec2(rect.width() - 8.0, SUGGESTION),
        );
        let resp = ui.interact(r, id.with(("mention", i)), Sense::click());
        if resp.hovered() {
            *active = i;
        }
        if i == current {
            ui.painter().rect_filled(r, corner(5.0), c.hover);
        }
        let style = TextStyle::new(14.0, 400.0, 1.5);
        let label = Block::single(ui, &format!("@{}", s.word()), style, c.text);
        label.paint(ui.painter(), pos2(r.left() + 10.0, r.top() + 6.0));
        if let Suggestion::Named(Member {
            kind: Kind::Role(color),
            ..
        }) = *s
        {
            // A role's dot after its name (GEL-107), as a name's role dot.
            let center = pos2(
                r.left() + 10.0 + label.width() + 6.0 + 4.0,
                r.top() + 6.0 + style.line_px() / 2.0,
            );
            crate::screens::shell::common::role_name_dot(ui.painter(), &theme, center, color);
        }
        let note = match s {
            Suggestion::Everyone => Some(texts::mention_everyone()),
            Suggestion::Here => Some(texts::mention_here()),
            Suggestion::Named(_) => None,
        };
        if let Some(note) = note {
            Block::single(ui, note, TextStyle::new(12.0, 400.0, 1.5), c.muted).paint(
                ui.painter(),
                pos2(r.left() + 10.0 + label.width() + 8.0, r.top() + 6.0 + 2.0),
            );
        }
        if resp.clicked() {
            out.pick = Some(s.clone());
        }
    }
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.bottom() - 1.0);
    if keys {
        let (down, up, enter, tab, esc) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                super::consume_plain(i, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if tab {
            // egui read the Tab before the pass: the field keeps the keyboard.
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        if down {
            *active = (current + 1) % list.len();
        }
        if up {
            *active = (current + list.len() - 1) % list.len();
        }
        if enter || tab {
            out.pick = Some(list[current].clone());
        }
        out.dismissed = esc;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(n: u128, name: &str) -> Member {
        Member::person(Uuid::from_u128(n), name)
    }

    fn role(n: u128, name: &str) -> Member {
        Member {
            id: Uuid::from_u128(n),
            name: name.into(),
            kind: Kind::Role(RoleColor::Blue),
        }
    }

    #[test]
    fn wire_round_trip() {
        let members = [
            member(1, "Ada"),
            member(2, "Ada Lovelace"),
            member(3, "Tom"),
        ];
        let picked = HashMap::new();
        let wire = to_wire("hi @Ada Lovelace and @Tom, `@Tom`", &members, &picked);
        assert_eq!(
            wire,
            format!(
                "hi <@{}> and <@{}>, `@Tom`",
                Uuid::from_u128(2),
                Uuid::from_u128(3)
            )
        );
        assert_eq!(
            from_wire(&wire, &members),
            "hi @Ada Lovelace and @Tom, `@Tom`"
        );
        assert_eq!(to_wire("mail@Tom", &members, &picked), "mail@Tom");
    }

    /// The rows with their padding and the rule, at most 240px of them.
    #[test]
    fn list_height_follows_the_suggestions() {
        assert_eq!(list_height(0), 0.0);
        assert_eq!(list_height(2), 75.0);
        assert_eq!(list_height(8), 241.0);
    }

    #[test]
    fn suggesting() {
        assert_eq!(mention_at("hey @to", 7), Some((4, "to".into())));
        assert_eq!(mention_at("hey@to", 6), None);
        assert_eq!(mention_at("(@", 2), Some((1, String::new())));
        let members = [member(1, "Tom"), member(2, "Atom"), member(3, "Lena")];
        let got = suggestions("to", &members, Some(Uuid::from_u128(3)), true);
        assert_eq!(
            got,
            vec![
                Suggestion::Named(members[0].clone()),
                Suggestion::Named(members[1].clone())
            ]
        );
        let (text, caret) = insert_mention("hi @to x", 3, "to", &got[0]);
        assert_eq!(text, "hi @Tom x");
        assert_eq!(caret, 8);
    }

    /// GEL-107: `@Role` goes out as `<@&id>` and comes back as `@Role`;
    /// code stays as typed, and a token of a role nobody knows stays.
    #[test]
    fn a_role_goes_to_the_wire_and_back() {
        let members = [member(1, "Tom"), role(10, "Moderation")];
        let wire = to_wire(
            "@Moderation und @Tom, `@Moderation`",
            &members,
            &HashMap::new(),
        );
        let (moderation, tom) = (Uuid::from_u128(10), Uuid::from_u128(1));
        assert_eq!(
            wire,
            format!("<@&{moderation}> und <@{tom}>, `@Moderation`")
        );
        assert_eq!(
            from_wire(&wire, &members),
            "@Moderation und @Tom, `@Moderation`"
        );
        let upper = format!("<@&{}>", moderation.to_string().to_uppercase());
        assert_eq!(from_wire(&upper, &members), "@Moderation");
        let gone = format!("hi <@&{}>", Uuid::from_u128(11));
        assert_eq!(from_wire(&gone, &members), gone);
        // A role's id is no person's: `<@id>` of a role names nobody.
        let wrong = format!("<@{moderation}>");
        assert_eq!(from_wire(&wrong, &members), wrong);
    }

    /// A name a member and a role share stays text unless one was picked
    /// from the list, as a name two members share.
    #[test]
    fn a_name_a_member_and_a_role_share_needs_a_pick() {
        let members = [member(1, "Mod"), role(10, "Mod")];
        assert_eq!(to_wire("@Mod", &members, &HashMap::new()), "@Mod");
        let picked = |id: u128| HashMap::from([("Mod".to_owned(), Uuid::from_u128(id))]);
        assert_eq!(
            to_wire("@Mod", &members, &picked(10)),
            format!("<@&{}>", Uuid::from_u128(10))
        );
        assert_eq!(
            to_wire("@Mod", &members, &picked(1)),
            format!("<@{}>", Uuid::from_u128(1))
        );
    }

    /// People first, then roles, each by prefix then contained, then the
    /// keywords.
    #[test]
    fn roles_follow_people_in_the_suggestions() {
        let members = [
            role(10, "Autoren"),
            member(1, "Tom"),
            role(11, "Tontechnik"),
            member(2, "Atom"),
        ];
        let names =
            |got: Vec<Suggestion>| got.iter().map(|s| s.word().to_owned()).collect::<Vec<_>>();
        assert_eq!(
            names(suggestions("to", &members, None, true)),
            ["Tom", "Atom", "Tontechnik", "Autoren"]
        );
        assert_eq!(
            names(suggestions("", &members, None, true)),
            ["Tom", "Atom", "Autoren", "Tontechnik", "everyone", "here"]
        );
        let (text, caret) = insert_mention(
            "an @ton",
            3,
            "ton",
            &Suggestion::Named(role(11, "Tontechnik")),
        );
        assert_eq!(text, "an @Tontechnik ");
        assert_eq!(caret, 15);
    }

    /// Offered are the roles the author mentions with effect: the
    /// mentionable ones, or all for who may use `@everyone`.
    #[test]
    fn the_roles_offered_are_those_that_reach_their_holders() {
        let detail = |permissions: &[&str]| -> ServerDetail {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::nil(), "name": "Wohnzimmer", "owner_id": Uuid::from_u128(100),
                "icon_url": null, "created_at": "2026-01-01T00:00:00Z", "role": "member",
                "default_notify_level": "all",
                "blocked": false, "member_permissions": [], "permissions": permissions,
                "categories": [], "channels": [], "members": [],
                "roles": [
                    {"id": Uuid::from_u128(10), "server_id": Uuid::nil(), "name": "Moderation",
                     "color": "blue", "permissions": [], "position": 0,
                     "created_at": "2026-01-01T00:00:00Z", "mentionable": false},
                    {"id": Uuid::from_u128(11), "server_id": Uuid::nil(), "name": "Spieler",
                     "color": "green", "permissions": [], "position": 1,
                     "created_at": "2026-01-01T00:00:00Z", "mentionable": true},
                ],
            }))
            .expect("detail")
        };
        let offered = |d: &ServerDetail| offered_roles(d).map(|m| m.name).collect::<Vec<_>>();
        assert_eq!(offered(&detail(&[])), ["Spieler"]);
        assert_eq!(
            offered(&detail(&["mention_everyone"])),
            ["Moderation", "Spieler"]
        );
        let names = server_names(&detail(&[]));
        assert_eq!(names[&format!("&{}", Uuid::from_u128(10))], "Moderation");
    }

    /// Readable text: people and roles by name, the unknown ones as such.
    #[test]
    fn mentions_read_as_names() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let names = super::names(&[
            member(0x3796349f_6f8f_4bcf_826f_d2237e2fe9d3, "Jonas"),
            role(10, "Moderation"),
        ]);
        let text = format!(
            "hi <@3796349F-6f8f-4bcf-826f-d2237e2fe9d3>, <@&{}> und <@{}> <@&{}>",
            Uuid::from_u128(10),
            Uuid::nil(),
            Uuid::from_u128(11)
        );
        assert_eq!(
            readable(&text, &names),
            "hi @Jonas, @Moderation und @Unbekannt @unbekannte Rolle"
        );
        assert_eq!(readable("a <@x> <@&y> b", &names), "a <@x> <@&y> b");
    }
}
