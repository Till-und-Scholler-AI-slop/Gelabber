//! Mentions in drafts (web/src/messages/mentions.ts): the composer shows
//! `@Name`, the wire carries `<@user-id>`, or `<@&role-id>` for a role
//! (GEL-107); the `@…` suggestions. A channel is `#name` in the composer and
//! `<#channel-id>` on the wire (GEL-338); it mentions nobody. A server's own
//! emoji is `:name:` and `<:name:id>` (GEL-349); emoji_codes.rs sends it.

use std::collections::HashMap;
use std::ops::Range;

use gelabber_client::{
    Channel, ChannelKind, Permission, RoleColor, ServerDetail, ServerEmoji, ServerRole, State,
};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::emoji_codes;
use super::markdown::{self, Inline, TimeStyle};
use crate::screens::server_settings::roles::fold;

/// What an `@Name`, a `#name` or a `:name:` names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Person(Face),
    /// A role of the server, in its colour (GEL-107).
    Role(RoleColor),
    /// A channel of the server (GEL-338), with its category's name, which
    /// tells two channels of one name apart.
    Channel {
        channel: ChannelKind,
        category: Option<String>,
    },
    /// One of the server's own emoji (GEL-349) and where its picture is.
    Emoji {
        url: String,
    },
}

/// What the suggestions show of a person beside the name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub username: Option<String>,
    pub avatar: Option<String>,
    /// The viewer's nickname for them (GEL-313): the suggestions find them
    /// by it too, and still insert the name the server shows.
    pub nickname: Option<String>,
    /// The account's name where a nickname in the server (GEL-91) stands
    /// in the member's name: the suggestions find them by it too, and the
    /// initials come from it.
    pub account: Option<String>,
    /// A bot (GEL-292).
    pub bot: bool,
}

/// Someone, a role, a channel or a server's emoji a draft can name.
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
            kind: Kind::Person(Face::default()),
        }
    }

    /// A member by the name (GEL-91) and the picture (GEL-94) everyone in
    /// the server sees; a draft and its mentions show the name.
    pub fn of_server(member: &gelabber_client::Member) -> Self {
        let face = Face {
            username: Some(member.username.clone()),
            avatar: member.server_avatar().map(str::to_owned),
            nickname: None,
            account: member.nickname.is_some().then(|| member.name.clone()),
            bot: member.bot,
        };
        Self::person(member.user_id, member.server_name()).with_face(face)
    }

    pub fn is_bot(&self) -> bool {
        matches!(&self.kind, Kind::Person(face) if face.bot)
    }

    pub fn with_face(self, face: Face) -> Self {
        Self {
            kind: Kind::Person(face),
            ..self
        }
    }

    pub fn role(role: &ServerRole) -> Self {
        Self {
            id: role.id,
            name: role.name.clone(),
            kind: Kind::Role(role.color),
        }
    }

    pub fn emoji(emoji: &ServerEmoji) -> Self {
        Self {
            id: emoji.id,
            name: emoji.name.clone(),
            kind: Kind::Emoji {
                url: emoji.url.clone(),
            },
        }
    }

    /// What name maps (`names`) are keyed by: the id, `&` before a role's,
    /// `#` before a channel's and `:` before an emoji's.
    pub fn key(&self) -> String {
        match self.kind {
            Kind::Person(_) => self.id.to_string(),
            Kind::Role(_) => format!("&{}", self.id),
            Kind::Channel { .. } => format!("#{}", self.id),
            Kind::Emoji { .. } => format!(":{}", self.id),
        }
    }

    pub fn is_person(&self) -> bool {
        matches!(self.kind, Kind::Person(_))
    }

    pub fn is_channel(&self) -> bool {
        matches!(self.kind, Kind::Channel { .. })
    }

    /// Whether its name, or a person's nickname (GEL-313), account name
    /// and username (GEL-91), `fits` the query `q`, both as [`fold`] has
    /// them.
    fn matches(&self, q: &str, fits: impl Fn(&str, &str) -> bool) -> bool {
        let others = match &self.kind {
            Kind::Person(face) => [&face.nickname, &face.account, &face.username],
            _ => [&None; 3],
        };
        std::iter::once(self.name.as_str())
            .chain(others.into_iter().filter_map(Option::as_deref))
            .any(|name| fits(&fold(name), q))
    }

    /// The name the initials come from: the account's.
    pub fn account_name(&self) -> &str {
        match &self.kind {
            Kind::Person(Face {
                account: Some(account),
                ..
            }) => account,
            _ => &self.name,
        }
    }

    /// The viewer's nicknames on the people among `members` (GEL-313).
    pub fn with_nicknames(members: Vec<Member>, s: &gelabber_client::State) -> Vec<Member> {
        members
            .into_iter()
            .map(|mut m| {
                if let Kind::Person(face) = &mut m.kind {
                    face.nickname = s.nickname(m.id).map(str::to_owned);
                }
                m
            })
            .collect()
    }

    fn is_mentioned(&self) -> bool {
        matches!(self.kind, Kind::Person(_) | Kind::Role(_))
    }

    /// Its token in a message.
    pub fn token(&self) -> String {
        match self.kind {
            Kind::Person(_) | Kind::Role(_) => format!("<@{}>", self.key()),
            Kind::Channel { .. } => format!("<{}>", self.key()),
            Kind::Emoji { .. } => format!("<:{}:{}>", self.name, self.id),
        }
    }

    /// What a draft shows for it.
    pub fn shown(&self) -> String {
        match self.kind {
            Kind::Person(_) | Kind::Role(_) => format!("@{}", self.name),
            Kind::Channel { .. } => format!("#{}", self.name),
            Kind::Emoji { .. } => format!(":{}:", self.name),
        }
    }

    /// What `to_wire`'s `picked` keys it by: its name, `#name` for a
    /// channel.
    pub fn pick(&self) -> (String, Uuid) {
        let name = if self.is_channel() {
            self.shown()
        } else {
            self.name.clone()
        };
        (name, self.id)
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

/// What names in a server's drafts can mean: every member, role, channel
/// and emoji.
pub fn server_members(detail: &ServerDetail) -> Vec<Member> {
    detail
        .members
        .iter()
        .map(Member::of_server)
        .chain(detail.roles.iter().map(Member::role))
        .chain(server_channels(detail))
        .chain(detail.emoji.iter().map(Member::emoji))
        .collect()
}

/// What the `@…`, `#…` and `:…` suggestions offer in `channel`
/// (`mentionable`): who sees it, the roles this account mentions with effect,
/// and the server's channels and emoji.
pub fn mentionable(detail: &ServerDetail, channel: &Channel) -> Vec<Member> {
    crate::screens::shell::access::members_who_see(detail, channel)
        .into_iter()
        .map(Member::of_server)
        .chain(offered_roles(detail))
        .chain(server_channels(detail))
        .chain(detail.emoji.iter().map(Member::emoji))
        .collect()
}

/// Every name a server's tokens may carry, by [`Member::key`].
pub fn server_names(detail: &ServerDetail) -> HashMap<String, String> {
    names(&server_members(detail))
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

/// [`names`] of a server's `members` with each person's chip as the reader
/// sees them there (GEL-91): [`Member::of_server`] carries the nickname in
/// the server, the reader's own nickname for them (GEL-313) comes on top.
pub fn shown_names(members: &[Member], s: &State) -> HashMap<String, String> {
    members
        .iter()
        .map(|m| match m.kind {
            Kind::Person(_) => (m.key(), s.display_name(m.id, &m.name).to_owned()),
            _ => (m.key(), m.name.clone()),
        })
        .collect()
}

/// The channels of `detail` as a draft names them, in the sidebar's order.
pub fn server_channels(detail: &ServerDetail) -> Vec<Member> {
    crate::screens::shell::channel_sidebar::channel_order(detail)
        .into_iter()
        .filter_map(|id| detail.channels.iter().find(|c| c.id == id))
        .map(|channel| Member {
            id: channel.id,
            name: channel.name().to_owned(),
            kind: Kind::Channel {
                channel: channel.kind,
                category: channel.category_id.and_then(|id| {
                    let category = detail.categories.iter().find(|c| c.id == id)?;
                    Some(category.name().to_owned())
                }),
            },
        })
        .collect()
}

/// A channel as a message shows it (GEL-338).
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelTag {
    pub server: Uuid,
    pub name: String,
    pub kind: ChannelKind,
}

/// Every channel this client knows: those of the servers it has loaded. The
/// API lists only channels the reader sees, so a channel hidden from them
/// has no name here.
pub type Channels = HashMap<Uuid, ChannelTag>;

pub fn known_channels(state: &State) -> Channels {
    state
        .server_details
        .keys()
        .filter_map(|server| Some((*server, state.detail(*server)?)))
        .flat_map(|(server, detail)| {
            detail.channels.iter().map(move |channel| {
                let tag = ChannelTag {
                    server,
                    name: channel.name().to_owned(),
                    kind: channel.kind,
                };
                (channel.id, tag)
            })
        })
        .collect()
}

/// `content` with what `shown` returns for each token, given also the
/// character before it, if that is none of another token; the others stay.
fn replace_tokens(
    content: &str,
    shown: impl Fn(&Inline, Option<char>) -> Option<String>,
) -> String {
    if !content.contains('<') {
        return content.to_owned();
    }
    let chars: Vec<char> = content.chars().collect();
    let mut out = String::with_capacity(content.len());
    let mut i = 0;
    let mut before = None;
    while i < chars.len() {
        if let Some((node, len)) = markdown::token_at(&chars, i)
            && let Some(text) = shown(&node, before)
        {
            out.push_str(&text);
            i += len;
            before = None;
        } else {
            out.push(chars[i]);
            before = Some(chars[i]);
            i += 1;
        }
    }
    out
}

/// `emojiOfToday`: `content` with the tokens of the server's own emoji as a
/// pick writes them today: an emoji renamed since is the same one.
pub fn emoji_of_today(content: &str, members: &[Member]) -> String {
    replace_tokens(content, |token, _| match token {
        Inline::Emoji { .. } => named_by(token, members).map(Member::token),
        _ => None,
    })
}

/// `readableMentions`: text for a preview, a notification or a reply line,
/// every token as `@Name` by `names` ([`Member::key`]); a person nobody
/// knows as "@Unbekannt", a role as "@unbekannte Rolle". A channel reads as
/// `#name`, one the reader does not see as "#unbekannter Kanal", a time in
/// the reader's time zone, and a server's emoji as `:name:`, with the name it
/// was written with where `names` has none.
pub fn readable(text: &str, names: &HashMap<String, String>, channels: &Channels) -> String {
    let named = |key: &str, unknown: &str| {
        let name = names.get(key).map_or(unknown, String::as_str);
        Some(format!("@{name}"))
    };
    replace_tokens(text, |token, _| match token {
        Inline::Mention(id) => named(id, texts::mention_unknown()),
        Inline::RoleMention(id) => named(&format!("&{id}"), texts::mention_unknown_role()),
        Inline::Channel(id) => Some(
            Uuid::parse_str(id)
                .ok()
                .and_then(|id| channels.get(&id))
                .map_or_else(
                    || texts::channel_unknown().to_owned(),
                    |channel| format!("#{}", channel.name),
                ),
        ),
        Inline::Time { at, .. } => Some(super::time::format_moment(
            *at,
            TimeStyle::Date,
            chrono::Utc::now(),
        )),
        Inline::Emoji { id, name } => {
            let name = names.get(&format!(":{id}")).unwrap_or(name);
            Some(format!(":{name}:"))
        }
        _ => None,
    })
}

/// Who of `members` a token names.
fn named_by<'a>(token: &Inline, members: &'a [Member]) -> Option<&'a Member> {
    let (id, of_kind): (_, fn(&Kind) -> bool) = match token {
        Inline::Emoji { id, .. } => {
            return members
                .iter()
                .find(|m| m.id == *id && matches!(m.kind, Kind::Emoji { .. }));
        }
        Inline::Mention(id) => (id, |kind| matches!(kind, Kind::Person(_))),
        Inline::RoleMention(id) => (id, |kind| matches!(kind, Kind::Role(_))),
        Inline::Channel(id) => (id, |kind| matches!(kind, Kind::Channel { .. })),
        _ => return None,
    };
    let id = Uuid::parse_str(id).ok()?;
    members.iter().find(|m| m.id == id && of_kind(&m.kind))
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

/// What the composer shows: `@Name` for every token of a known member or
/// role, `#name` for a known channel, `:name:` for a known emoji unless it
/// would be sent as text there.
pub fn from_wire(content: &str, members: &[Member]) -> String {
    replace_tokens(content, |token, before| {
        let text_there = matches!(token, Inline::Emoji { .. }) && emoji_codes::blocks_code(before);
        named_by(token, members)
            .filter(|_| !text_there)
            .map(Member::shown)
    })
}

/// The text as it is copied: as [`from_wire`], and every emoji of a server
/// as `:name:`.
pub fn copied(content: &str, members: &[Member]) -> String {
    replace_tokens(&from_wire(content, members), |token, _| match token {
        Inline::Emoji { name, .. } => {
            Some(named_by(token, members).map_or_else(|| format!(":{name}:"), Member::shown))
        }
        _ => None,
    })
}

/// `namesIn`: who each name of `content` names, from its tokens, as
/// `to_wire` takes it. An edit keeps the person, role or channel it named
/// even where two share the name; no two emoji do.
pub fn names_in(content: &str, members: &[Member]) -> HashMap<String, Uuid> {
    let chars: Vec<char> = content.chars().collect();
    (0..chars.len())
        .filter_map(|i| markdown::token_at(&chars, i))
        .filter_map(|(token, _)| named_by(&token, members))
        .filter(|m| !matches!(m.kind, Kind::Emoji { .. }))
        .map(Member::pick)
        .collect()
}

fn mention_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// What is sent: every `@Name` of a member or role becomes its token,
/// longer names first; a name two of them share (two members, or a member
/// and a role) stays text unless picked. `#name` of a channel goes the same
/// way.
pub fn to_wire(text: &str, members: &[Member], picked: &HashMap<String, Uuid>) -> String {
    let named = named_in(text, members, picked);
    if named.is_empty() {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for Named { at, token } in named {
        out.extend(&chars[copied..at.start]);
        out.push_str(&token);
        copied = at.end;
    }
    out.extend(&chars[copied..]);
    out
}

/// An `@Name` or `#name` of a draft and the token it is sent as.
pub struct Named {
    /// In chars.
    pub at: Range<usize>,
    pub token: String,
}

/// What `to_wire` replaces, in order.
pub fn named_in(text: &str, members: &[Member], picked: &HashMap<String, Uuid>) -> Vec<Named> {
    let mut named = mentions_in(text, members, picked);
    if text.contains('#') {
        let mut chars: Vec<char> = text.chars().collect();
        stand_in(&mut chars, &named);
        named.extend(channels_in(&chars, members, picked));
        named.sort_by_key(|n| n.at.start);
    }
    named
}

/// Puts what reads like its token, and is as long as it was, in the place
/// of every name: the Markdown around it parses as it will on the wire.
pub fn stand_in(text: &mut [char], named: &[Named]) {
    for Named { at, .. } in named {
        text[at.clone()].fill('\u{1}');
        text[at.start] = '<';
        text[at.start + 1] = '@';
    }
}

fn mentions_in(text: &str, members: &[Member], picked: &HashMap<String, Uuid>) -> Vec<Named> {
    let mut named: Vec<&Member> = members
        .iter()
        .filter(|m| m.is_mentioned() && !m.name.trim().is_empty())
        .filter(|m| {
            let lower = m.name.to_lowercase();
            lower != "everyone" && lower != "here"
        })
        .collect();
    if named.is_empty() || !text.contains('@') {
        return Vec::new();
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
    let mut out = Vec::new();
    let mut next = 0;
    for (index, segment) in code_segments(text).iter().enumerate() {
        let chars: Vec<char> = segment.chars().collect();
        let from = next;
        next += chars.len();
        if index % 2 == 1 {
            continue;
        }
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
                    out.push(Named {
                        at: from + i..from + end,
                        token: m.token(),
                    });
                    i = end;
                    continue;
                }
            }
            i += 1;
        }
    }
    out
}

/// Every `#name` of a channel, in prose only: the `#name` at the end of an
/// address stays part of it.
fn channels_in(chars: &[char], members: &[Member], picked: &HashMap<String, Uuid>) -> Vec<Named> {
    let mut named: Vec<(&Member, Vec<char>)> = members
        .iter()
        .filter(|m| m.is_channel() && !m.name.trim().is_empty())
        .map(|m| (m, m.shown().chars().collect()))
        .collect();
    if named.is_empty() {
        return Vec::new();
    }
    named.sort_by_key(|(_, shown)| std::cmp::Reverse(shown.len()));
    let spans = markdown::prose_spans(chars);
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let lead_ok =
            i == 0 || !(chars[i - 1].is_alphanumeric() || "_#&/<-".contains(chars[i - 1]));
        let found = (chars[i] == '#' && lead_ok)
            .then(|| {
                named.iter().find(|(_, shown)| {
                    let end = i + shown.len();
                    chars[i..].starts_with(shown)
                        && chars.get(end).is_none_or(|c| !mention_char(*c))
                        && spans.iter().any(|s| s.start <= i && end <= s.end)
                })
            })
            .flatten();
        let Some((first, shown)) = found else {
            i += 1;
            continue;
        };
        let same: Vec<&Member> = named
            .iter()
            .map(|(m, _)| *m)
            .filter(|m| m.name == first.name)
            .collect();
        let pick = picked.get(&first.shown());
        let channel = same.iter().find(|m| Some(&m.id) == pick);
        if let Some(channel) = channel.or(same.first().filter(|_| same.len() == 1)) {
            out.push(Named {
                at: i..i + shown.len(),
                token: channel.token(),
            });
        }
        i += shown.len();
    }
    out
}

/// The `#…` typed at the caret, with a letter in it (`channelAt`): neither
/// the mark of a heading nor "#1" opens the list. None in code and after a
/// backslash, where nothing is converted either.
pub fn channel_at(text: &str, caret: usize) -> Option<(usize, String)> {
    let (at, query) = typed_at(text, caret, '#')?;
    if query.contains('#') || !query.chars().any(char::is_alphabetic) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let prose = markdown::prose_spans(&chars)
        .iter()
        .any(|span| span.contains(&at));
    (prose && !super::composer::in_open_fence(text, caret)).then_some((at, query))
}

/// `matching`: the channels of `members` whose name starts with the query,
/// then those that contain it, up to 8.
pub fn channel_suggestions<'a>(query: &str, members: &'a [Member]) -> Vec<&'a Member> {
    matching(query, members.iter().filter(|m| m.is_channel()))
}

/// The same of the server's emoji.
pub fn emoji_suggestions<'a>(query: &str, members: &'a [Member]) -> Vec<&'a Member> {
    let emoji = |m: &&Member| matches!(m.kind, Kind::Emoji { .. });
    matching(query, members.iter().filter(emoji))
}

fn matching<'a>(query: &str, members: impl Iterator<Item = &'a Member>) -> Vec<&'a Member> {
    let q = fold(query);
    let (starts, rest): (Vec<&Member>, Vec<&Member>) = members
        .filter(|m| m.matches(&q, |name, q| name.contains(q)))
        .partition(|m| m.matches(&q, |name, q| name.starts_with(q)));
    starts.into_iter().chain(rest).take(8).collect()
}

/// The `@…` typed at the caret (char index): where it starts and the query.
pub fn mention_at(text: &str, caret: usize) -> Option<(usize, String)> {
    typed_at(text, caret, '@')
}

/// What follows `mark` at the caret, if the mark starts a word.
fn typed_at(text: &str, caret: usize, mark: char) -> Option<(usize, String)> {
    let before: Vec<char> = text.chars().take(caret).collect();
    let mut query = Vec::new();
    let mut i = before.len();
    while i > 0 {
        let c = before[i - 1];
        if c == mark {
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
    let q = fold(query);
    let others: Vec<&Member> = members
        .iter()
        .filter(|m| Some(m.id) != me && m.is_mentioned())
        .collect();
    let mut out = Vec::new();
    for role in [false, true] {
        let kind: Vec<&Member> = others
            .iter()
            .copied()
            .filter(|m| matches!(m.kind, Kind::Role(_)) == role)
            .collect();
        let starts = |m: &&Member| m.matches(&q, |name, q| name.starts_with(q));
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
                .filter(|m| !starts(m) && m.matches(&q, |name, q| name.contains(q)))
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
    }

    /// GEL-1043: "@jose" finds José, before who only contains it.
    #[test]
    fn suggesting_ignores_accents() {
        let members = [member(1, "San José"), member(2, "José"), member(3, "Lena")];
        let found = [&members[1], &members[0]].map(|m| Suggestion::Named(m.clone()));
        for query in ["jose", "JOSÉ"] {
            assert_eq!(suggestions(query, &members, None, false), found, "{query}");
        }
    }

    /// GEL-91: a member with a nickname in the server goes by it in
    /// drafts and is found by it, by the account's name and by the
    /// username; the initials stay the account's.
    #[test]
    fn a_nickname_in_the_server_names_and_finds_the_member() {
        let jonas: gelabber_client::Member = serde_json::from_value(serde_json::json!({
            "user_id": Uuid::from_u128(7), "name": "Jonas Weber", "username": "jw",
            "nickname": "Joker", "deactivated": false, "bot": false, "avatar_url": null,
            "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
            "accent_color": null, "avatar_decoration": null, "role": "member",
            "role_ids": []
        }))
        .unwrap();
        let joker = Member::of_server(&jonas);
        assert_eq!(joker.name, "Joker");
        assert_eq!(joker.account_name(), "Jonas Weber");
        let members = [member(1, "Tom"), joker.clone()];
        for query in ["jok", "web", "jw"] {
            assert_eq!(
                suggestions(query, &members, None, false),
                vec![Suggestion::Named(joker.clone())],
                "{query}"
            );
        }
        let wire = to_wire("hi @Joker", &members, &HashMap::new());
        assert_eq!(wire, format!("hi <@{}>", Uuid::from_u128(7)));
        assert_eq!(from_wire(&wire, &members), "hi @Joker");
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
    }

    /// Offered are the roles the author mentions with effect: the
    /// mentionable ones, or all for who may use `@everyone`.
    #[test]
    fn the_roles_offered_are_those_that_reach_their_holders() {
        let detail = |permissions: &[&str]| -> ServerDetail {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::nil(), "name": "Wohnzimmer", "owner_id": Uuid::from_u128(100),
                "icon_url": null, "created_at": "2026-01-01T00:00:00Z", "role": "member",
                "default_notify_level": "all", "afk_timeout_s": 900,
                "description": "", "join_approval": false, "join_message_required": false,
                "role_choice": false, "needs_rules": false,
                "adult": false, "adult_notice": false, "channel_notices": [],
                "blocked": false, "member_permissions": [], "permissions": permissions,
                "categories": [], "channels": [], "members": [],
                "roles": [
                    {"id": Uuid::from_u128(10), "server_id": Uuid::nil(), "name": "Moderation",
                     "color": "blue", "permissions": [], "position": 0,
                     "created_at": "2026-01-01T00:00:00Z", "mentionable": false},
                    {"id": Uuid::from_u128(11), "server_id": Uuid::nil(), "name": "Spieler",
                     "color": "green", "permissions": [], "position": 1,
                     "created_at": "2026-01-01T00:00:00Z", "mentionable": true},
                ], "emoji": [],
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
            readable(&text, &names, &HashMap::new()),
            "hi @Jonas, @Moderation und @Unbekannt @unbekannte Rolle"
        );
        assert_eq!(
            readable("a <@x> <@&y> b", &names, &HashMap::new()),
            "a <@x> <@&y> b"
        );
    }

    fn channel(n: u128, name: &str, category: Option<&str>) -> Member {
        Member {
            id: Uuid::from_u128(n),
            name: name.into(),
            kind: Kind::Channel {
                channel: ChannelKind::Text,
                category: category.map(str::to_owned),
            },
        }
    }

    /// GEL-338: `#name` goes out as `<#id>` and comes back; what names no
    /// channel, code and the end of an address stay as typed.
    #[test]
    fn a_channel_goes_to_the_wire_and_back() {
        let members = [
            member(1, "Ada"),
            channel(10, "allgemein", None),
            channel(11, "allgemein-plan", None),
        ];
        let wire = |text: &str| to_wire(text, &members, &HashMap::new());
        let draft = "@Ada schau in #allgemein, dann (#allgemein-plan).";
        let sent = format!(
            "<@{}> schau in <#{}>, dann (<#{}>).",
            Uuid::from_u128(1),
            Uuid::from_u128(10),
            Uuid::from_u128(11)
        );
        assert_eq!(wire(draft), sent);
        assert_eq!(from_wire(&sent, &members), draft);
        for text in [
            "#allgemeines",
            "#unbekannt",
            "x#allgemein",
            "`#allgemein`",
            "```\n#allgemein\n```",
            "\\#allgemein",
            "https://example.org/a#allgemein",
            "https://example.org/#allgemein",
        ] {
            assert_eq!(wire(text), text);
        }
    }

    /// A name two channels share stays text unless one was picked; an edit
    /// keeps the channel the message linked.
    #[test]
    fn a_name_two_channels_share_needs_a_pick() {
        let members = [channel(10, "pläne", None), channel(11, "pläne", None)];
        assert_eq!(to_wire("#pläne", &members, &HashMap::new()), "#pläne");
        let content = format!("siehe <#{}>", Uuid::from_u128(11));
        let draft = from_wire(&content, &members);
        assert_eq!(draft, "siehe #pläne");
        let picked = names_in(&content, &members);
        assert_eq!(to_wire(&draft, &members, &picked), content);
    }

    /// GEL-349: a server's emoji reads as `:name:`, by its name of today
    /// where it is known; it is nobody an `@` offers.
    #[test]
    fn a_servers_emoji_reads_as_its_name() {
        let party = Member {
            id: Uuid::from_u128(5),
            name: "party".into(),
            kind: Kind::Emoji { url: "/e".into() },
        };
        let text = format!(
            "<:old:{}> <:weg:{}>",
            Uuid::from_u128(5),
            Uuid::from_u128(6)
        );
        let names = names(std::slice::from_ref(&party));
        assert_eq!(readable(&text, &names, &HashMap::new()), ":party: :weg:");
        assert_eq!(suggestions("par", &[party], None, false), []);
    }

    /// `#` and a letter suggest the channels, not the people.
    #[test]
    fn suggesting_channels() {
        let typed = |text: &str| channel_at(text, text.chars().count()).map(|(_, query)| query);
        assert_eq!(typed("siehe #pl"), Some("pl".into()));
        for text in ["#", "## Titel", "#1", "a#pl", "`#pl", "```\n#pl", "\\#pl"] {
            assert_eq!(typed(text), None, "{text}");
        }
        let members = [
            member(1, "Plauder"),
            channel(10, "ablage-pläne", None),
            channel(11, "pläne", Some("Projekte")),
        ];
        assert_eq!(
            channel_suggestions("PL", &members),
            [&members[2], &members[1]]
        );
        assert_eq!(
            suggestions("pl", &members, None, false),
            [Suggestion::Named(members[0].clone())]
        );
    }

    /// Readable text names channels and times, and no channel the reader
    /// does not see.
    #[test]
    fn channels_and_times_read_as_text() {
        use chrono::TimeZone;
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let tag = ChannelTag {
            server: Uuid::nil(),
            name: "allgemein".into(),
            kind: ChannelKind::Text,
        };
        let channels = HashMap::from([(Uuid::from_u128(10), tag)]);
        let at = chrono::Local
            .with_ymd_and_hms(2030, 11, 22, 20, 0, 0)
            .unwrap()
            .timestamp();
        let text = format!(
            "<#{}> <#{}> <t:{at}:R>",
            Uuid::from_u128(10),
            Uuid::from_u128(11)
        );
        assert_eq!(
            readable(&text, &HashMap::new(), &channels),
            "#allgemein #unbekannter Kanal Fr., 22. Nov. 2030, 20:00"
        );
    }
}
