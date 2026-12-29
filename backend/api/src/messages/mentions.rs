//! Mentions in message text (issue #241).
//!
//! The composer writes a mention of a user as `<@user-id>`, a token that
//! survives renames. `@everyone` mentions every member of the conversation,
//! `@here` the members online when the message is written. Text in code
//! (`` `…` `` and ``` fenced ``` blocks) mentions nobody.
//!
//! A role is mentioned as `<@&role-id>` (GEL-107), under the same rules for
//! code, escapes and links. In a server channel it reaches the role's
//! holders who see the channel, if the role belongs to the server and is
//! mentionable or the author holds `mention_everyone`; otherwise it is text.
//! They are stored among the mentions like named users, so everything that
//! reads mentions treats them alike. A DM has no roles.
//!
//! Only members are kept and never the author: a token for someone outside
//! the conversation mentions nobody and tells the author nothing.
//!
//! `@here` reaches invisible members (#590) too, but nobody else may learn
//! that it did (GEL-43): they are mentioned as `hidden`, which only they
//! read. Everything others read treats them as offline, so a member the
//! text names is reached by the name alone, as an offline one would be.
//! A member who blocks the author shows offline to them (GEL-316), so
//! `@here` treats them as invisible too (GEL-708).

use uuid::Uuid;

use super::MessagingChannel;
use crate::{
    error::ApiError,
    previews::urls::prose,
    servers::{channel::ChannelKind, permissions::Permission},
    state::AppState,
};

/// More named users than this are not kept; `@everyone` exists for that.
pub const MAX_USERS: usize = 100;
/// `@here` stores who was online; beyond this many it reaches the first
/// ones only, and `@everyone` is the way to reach a crowd.
pub const MAX_HERE: usize = 250;
/// `@everyone` / `@here` per author and server within [`EVERYONE_WINDOW`];
/// more are sent as plain text.
pub const EVERYONE_PER_WINDOW: u32 = 3;
pub const EVERYONE_WINDOW: std::time::Duration = std::time::Duration::from_secs(10 * 60);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub users: Vec<Uuid>,
    /// `<@&role-id>` tokens, once each in text order.
    pub roles: Vec<Uuid>,
    pub everyone: bool,
    pub here: bool,
    /// Distinct user and role tokens before the [`MAX_USERS`] cap: what a
    /// server's `mention_limit` counts (GEL-154).
    pub named: usize,
    /// More user or role tokens than [`MAX_USERS`]; only the first were kept.
    pub capped: bool,
}

/// An instance cap a message met (GEL-154): the send or edit answer names
/// it so the author learns that not everyone was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dropped {
    /// More than [`MAX_USERS`] users or roles; only the first were kept.
    Named,
    /// `@everyone` / `@here` with the right, but the window was used up.
    Everyone,
}

/// What an earlier version of an edited message already reached. An edit
/// that keeps such a ping does not spend the limit again: fixing a typo in
/// an `@everyone` message must not drop the ping.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Granted {
    pub everyone: bool,
    pub here: bool,
    /// Whom an earlier `@here` reached, where that is known. A kept `@here`
    /// reaches them again instead of whoever is online at the edit, so
    /// editing cannot ping more people.
    pub here_users: Option<Vec<Uuid>>,
    /// Those among `here_users` who were invisible then; they stay hidden.
    pub hidden: Vec<Uuid>,
}

impl Granted {
    /// From the stored message. `here_users` is the message's own record of
    /// whom `@here` reached (`messages.here_users`); a message written
    /// before it was kept (`None`) shows `@here` as mentions beyond the
    /// users the text names, which loses a named user `@here` also reached.
    /// `hidden` is `messages.hidden_mentions`.
    pub fn of(
        content: &str,
        mentions_everyone: bool,
        mentions: &[Uuid],
        here_users: Option<&[Uuid]>,
        hidden: &[Uuid],
    ) -> Self {
        let here_users = match here_users {
            Some(users) => Some(users.to_vec()),
            None => {
                let parsed = parse(content);
                // Role tokens came after `here_users` was kept: whom a
                // role reached is never `@here`'s.
                let beyond: Vec<Uuid> = if parsed.here && parsed.roles.is_empty() {
                    mentions
                        .iter()
                        .filter(|id| !parsed.users.contains(id))
                        .copied()
                        .collect()
                } else {
                    Vec::new()
                };
                (!beyond.is_empty()).then_some(beyond)
            }
        };
        let hidden = here_users
            .iter()
            .flatten()
            .filter(|id| hidden.contains(id))
            .copied()
            .collect();
        Self {
            everyone: mentions_everyone,
            here: mentions_everyone || here_users.is_some(),
            here_users,
            hidden,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    pub users: Vec<Uuid>,
    /// The roles mentioned with effect, in text order; their holders who
    /// see the channel are among `users`.
    pub roles: Vec<Uuid>,
    pub everyone: bool,
    /// Whom `@here` reached in a server channel, named or not; `None`
    /// without a granted `@here`. Stored so an edit can keep them.
    pub here_users: Option<Vec<Uuid>>,
    /// Those among `users` only they themselves see as mentioned: invisible
    /// members `@here` reached (GEL-43), and those who block the author
    /// (GEL-708).
    pub hidden: Vec<Uuid>,
    pub dropped: Vec<Dropped>,
}

impl Resolved {
    /// Who of `users` the message names in `content` or through a role and
    /// is not among `before` (GEL-217). Whom only `@here` reached is not
    /// named: an edit never pages a crowd, nor those hidden (GEL-43).
    pub fn named_anew(&self, content: &str, before: &[Uuid]) -> Vec<Uuid> {
        let by_name = parse(content).users;
        let here = self.here_users.as_deref().unwrap_or_default();
        self.users
            .iter()
            .filter(|id| by_name.contains(id) || !here.contains(id))
            .filter(|id| !before.contains(id))
            .copied()
            .collect()
    }
}

/// Escaped with a backslash (`\@everyone`, `\<@id>`): plain text, as the
/// web client's Markdown shows it.
fn escaped(text: &str, at: usize) -> bool {
    text[..at].chars().rev().take_while(|c| *c == '\\').count() % 2 == 1
}

/// `@word` on its own: not inside an address (`a@everyone.org`), a path
/// (`mastodon.social/@here`), a longer word (`@everyoneelse`) or after another `@` (`@@here`), and not
/// escaped.
fn has_keyword(text: &str, word: &str) -> bool {
    let needle = format!("@{word}");
    text.match_indices(&needle).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + needle.len()..].chars().next();
        let word_char = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
        !before.is_some_and(|c| word_char(c) || c == '@' || c == '/')
            && !after.is_some_and(|c| word_char(c) || c == '@')
            && !escaped(text, at)
    })
}

pub fn parse(content: &str) -> Parsed {
    let text = prose(content);
    let mut users = Vec::new();
    let mut roles = Vec::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find("<@") {
        let plain = escaped(rest, start);
        rest = &rest[start + 2..];
        let Some(end) = rest.find('>') else { break };
        let (list, id) = match rest[..end].strip_prefix('&') {
            Some(role) => (&mut roles, role),
            None => (&mut users, &rest[..end]),
        };
        // Not a token: look for the next `<@` right after this one, since
        // the `>` found may close a real token further on.
        let Ok(id) = Uuid::parse_str(id) else {
            continue;
        };
        if !plain && !list.contains(&id) {
            list.push(id);
        }
        rest = &rest[end + 1..];
    }
    let named = users.len() + roles.len();
    let capped = users.len() > MAX_USERS || roles.len() > MAX_USERS;
    users.truncate(MAX_USERS);
    roles.truncate(MAX_USERS);
    Parsed {
        users,
        roles,
        everyone: has_keyword(&text, "everyone"),
        here: has_keyword(&text, "here"),
        named,
        capped,
    }
}

/// The members a message by `author` mentions, for storing with it.
/// `granted` is what the message reached before an edit. `replied` is the
/// author of the message it answers, mentioned as if the text named them
/// (GEL-228); outside the conversation or the author themselves, nobody.
pub(crate) async fn resolve(
    state: &AppState,
    access: &MessagingChannel,
    author: Uuid,
    content: &str,
    granted: Granted,
    replied: Option<Uuid>,
) -> Result<Resolved, ApiError> {
    let mut parsed = parse(content);
    if let Some(id) = replied
        && !parsed.users.contains(&id)
    {
        parsed.users.push(id);
    }
    let mut dropped = Vec::new();
    if parsed.capped {
        dropped.push(Dropped::Named);
    }
    match access {
        // Only members are named. Two people: `@everyone` and `@here` both
        // mean the other one. In a group (GEL-311) they mean nobody.
        MessagingChannel::Dm { channel } | MessagingChannel::Group { channel, .. } => {
            let users: Vec<Uuid> = if parsed.users.is_empty() {
                Vec::new()
            } else {
                sqlx::query_scalar(
                    "SELECT user_id FROM channel_members WHERE channel_id=$1 AND user_id=ANY($2) \
                     AND user_id<>$3 ORDER BY user_id",
                )
                .bind(channel.id)
                .bind(&parsed.users)
                .bind(author)
                .fetch_all(&state.db)
                .await?
            };
            let everyone = channel.kind == ChannelKind::Dm && (parsed.everyone || parsed.here);
            Ok(Resolved {
                users,
                roles: Vec::new(),
                everyone,
                here_users: None,
                hidden: Vec::new(),
                dropped,
            })
        }
        MessagingChannel::Server { member, channel } => {
            let writer = ServerWriter {
                server: member.server.id,
                channel: channel.id,
                author,
                crowd: member.can(Permission::MentionEveryone),
            };
            in_server(state, writer, parsed, granted, dropped).await
        }
    }
}

/// The members a webhook's message mentions (GEL-337). Unless its settings
/// `allow` mentions, `@everyone`, `@here` and roles are plain text; people
/// it names are mentioned as by anyone.
pub(crate) async fn resolve_webhook(
    state: &AppState,
    server: Uuid,
    channel: Uuid,
    webhook: Uuid,
    content: &str,
    allow: bool,
) -> Result<Resolved, ApiError> {
    let mut parsed = parse(content);
    if !allow {
        parsed.everyone = false;
        parsed.here = false;
        parsed.roles.clear();
    }
    let writer = ServerWriter {
        server,
        channel,
        author: webhook,
        crowd: allow,
    };
    in_server(state, writer, parsed, Granted::default(), Vec::new()).await
}

/// Who writes in a server channel, for whom their message reaches.
#[derive(Clone, Copy)]
struct ServerWriter {
    server: Uuid,
    channel: Uuid,
    author: Uuid,
    /// Reaches `@everyone`, `@here` and roles that are not mentionable:
    /// `mention_everyone`, or a webhook's setting.
    crowd: bool,
}

async fn in_server(
    state: &AppState,
    writer: ServerWriter,
    parsed: Parsed,
    granted: Granted,
    mut dropped: Vec<Dropped>,
) -> Result<Resolved, ApiError> {
    // `@everyone` / `@here` need the right and stay within a few per
    // window; otherwise the message goes out without the ping. The
    // limiter is in memory, so with several API nodes it counts per
    // node. An edit keeping a ping it already had is not counted.
    let kept = if parsed.everyone {
        granted.everyone
    } else {
        granted.here
    };
    let wanted = (parsed.everyone || parsed.here) && writer.crowd;
    let crowd = wanted
        && (kept
            || state
                .limiter
                .hit(
                    "mention-everyone",
                    &format!("{}:{}", writer.server, writer.author),
                    EVERYONE_PER_WINDOW,
                    EVERYONE_WINDOW,
                )
                .is_ok());
    if wanted && !crowd {
        dropped.push(Dropped::Everyone);
    }
    let everyone = crowd && parsed.everyone;
    let here = crowd && parsed.here && !parsed.everyone;
    let (roles, holders) = reach_roles(state, writer, &parsed.roles).await?;
    let mut reached = Vec::new();
    let mut invisible = Vec::new();
    if here && let Some(before) = &granted.here_users {
        // An edit keeping `@here`: the same people as before.
        reached.extend(before.iter().copied());
        invisible = granted.hidden;
    } else if here {
        // Best effort: without Redis `@here` reaches nobody, the
        // message itself still goes out. Invisible members (#590)
        // are there all the same and are reached, and so are those
        // who block the author, to whom they show offline (GEL-708).
        match state.gateway.present_members(writer.server).await {
            Ok(online) => {
                let blockers = crate::blocks::blockers_of(&state.db, writer.author).await?;
                for entry in online
                    .into_iter()
                    .filter(|entry| entry.u != writer.author)
                    .take(MAX_HERE)
                {
                    reached.push(entry.u);
                    if entry.invisible || blockers.contains(&entry.u) {
                        invisible.push(entry.u);
                    }
                }
            }
            Err(error) => {
                tracing::debug!(error = error.code(), "@here without presence")
            }
        }
    }
    // An invisible member the text names, or a role of theirs,
    // counts as offline: the name reaches them, `@here` does not, so
    // dropping the name later does not show that `@here` had reached
    // them.
    reached.retain(|id| {
        !(invisible.contains(id) && (parsed.users.contains(id) || holders.contains(id)))
    });
    let mut wanted = parsed.users;
    wanted.extend(holders);
    wanted.extend(reached.iter().copied());
    // Only members who see the channel: a limited one mentions nobody
    // outside its roles.
    let users: Vec<Uuid> = if wanted.is_empty() {
        Vec::new()
    } else {
        sqlx::query_scalar(
            "SELECT m.user_id FROM server_members m \
             JOIN servers s ON s.id=m.server_id AND s.blocked_at IS NULL \
             WHERE m.server_id=$1 AND m.user_id=ANY($2) \
             AND m.user_id<>$3 AND channel_visible_to($4, m.user_id) ORDER BY m.user_id",
        )
        .bind(writer.server)
        .bind(&wanted)
        .bind(writer.author)
        .bind(writer.channel)
        .fetch_all(&state.db)
        .await?
    };
    // Members who see the channel only: someone who left or lost
    // sight since an earlier `@here` drops out.
    let here_users = here.then(|| {
        users
            .iter()
            .filter(|id| reached.contains(id))
            .copied()
            .collect()
    });
    let hidden = users
        .iter()
        .filter(|id| reached.contains(id) && invisible.contains(id))
        .copied()
        .collect();
    Ok(Resolved {
        users,
        roles,
        everyone,
        here_users,
        hidden,
        dropped,
    })
}

/// The roles among `tokens` that `writer` mentions with effect, in text
/// order: of this server, and mentionable or the writer reaches a crowd.
/// With them the first [`MAX_HERE`] of their holders who see the channel,
/// never the author.
async fn reach_roles(
    state: &AppState,
    writer: ServerWriter,
    tokens: &[Uuid],
) -> Result<(Vec<Uuid>, Vec<Uuid>), ApiError> {
    if tokens.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let roles: Vec<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM unnest($2::uuid[]) WITH ORDINALITY AS t(id, n) \
         JOIN server_roles r ON r.id=t.id \
         WHERE r.server_id=$1 AND (r.mentionable OR $3) ORDER BY t.n",
    )
    .bind(writer.server)
    .bind(tokens)
    .bind(writer.crowd)
    .fetch_all(&state.db)
    .await?;
    if roles.is_empty() {
        return Ok((roles, Vec::new()));
    }
    let holders: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT user_id FROM server_member_roles \
         WHERE server_id=$1 AND role_id=ANY($2) AND user_id<>$3 \
         AND channel_visible_to($4, user_id) ORDER BY user_id LIMIT $5",
    )
    .bind(writer.server)
    .bind(&roles)
    .bind(writer.author)
    .bind(writer.channel)
    .bind(MAX_HERE as i64)
    .fetch_all(&state.db)
    .await?;
    Ok((roles, holders))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0190f7a2-0000-7000-8000-00000000000a";
    const B: &str = "0190f7a2-0000-7000-8000-00000000000b";

    fn ids(list: &[&str]) -> Vec<Uuid> {
        list.iter().map(|id| Uuid::parse_str(id).unwrap()).collect()
    }

    /// GEL-217: an edit announces whom it names, by name or role, and
    /// nobody it mentioned before; whom only `@here` reached it leaves be.
    #[test]
    fn an_edit_announces_only_whom_it_names_anew() {
        const C: &str = "0190f7a2-0000-7000-8000-00000000000c";
        let resolved = |here: Option<&[&str]>| Resolved {
            // C holds a role the text names.
            users: ids(&[A, B, C]),
            roles: Vec::new(),
            everyone: false,
            here_users: here.map(ids),
            hidden: Vec::new(),
            dropped: Vec::new(),
        };
        let text = format!("<@{A}> <@{B}> <@&{C}>");
        assert_eq!(resolved(None).named_anew(&text, &ids(&[B])), ids(&[A, C]));
        // B is named and also online for `@here`; C only online.
        let here = format!("@here <@{A}> <@{B}>");
        assert_eq!(resolved(Some(&[B, C])).named_anew(&here, &[]), ids(&[A, B]));
    }

    #[test]
    fn granted_reads_here_from_mentions_beyond_the_named() {
        let named = format!("@here <@{A}>");
        assert_eq!(
            Granted::of(&named, false, &ids(&[A]), None, &[]),
            Granted::default()
        );
        assert_eq!(
            Granted::of(&named, false, &ids(&[A, B]), None, &[]),
            Granted {
                everyone: false,
                here: true,
                here_users: Some(ids(&[B])),
                hidden: Vec::new(),
            }
        );
        assert_eq!(
            Granted::of("@everyone", true, &[], None, &[]),
            Granted {
                everyone: true,
                here: true,
                here_users: None,
                hidden: Vec::new(),
            }
        );
    }

    /// The stored record wins: a named user `@here` also reached stays, and
    /// an `@here` that reached nobody is still granted.
    #[test]
    fn granted_prefers_the_stored_here_users() {
        let named = format!("@here <@{A}>");
        assert_eq!(
            Granted::of(&named, false, &ids(&[A, B]), Some(&ids(&[A, B])), &[]),
            Granted {
                everyone: false,
                here: true,
                here_users: Some(ids(&[A, B])),
                hidden: Vec::new(),
            }
        );
        assert_eq!(
            Granted::of("@here", false, &[], Some(&[]), &[]),
            Granted {
                everyone: false,
                here: true,
                here_users: Some(Vec::new()),
                hidden: Vec::new(),
            }
        );
    }

    /// Whom `@here` reached hidden (GEL-43) stays hidden on an edit; a
    /// hidden mention without the `@here` that made it is none.
    #[test]
    fn granted_keeps_the_hidden_among_whom_here_reached() {
        assert_eq!(
            Granted::of(
                "@here",
                false,
                &ids(&[A, B]),
                Some(&ids(&[A, B])),
                &ids(&[B])
            ),
            Granted {
                everyone: false,
                here: true,
                here_users: Some(ids(&[A, B])),
                hidden: ids(&[B]),
            }
        );
        assert_eq!(
            Granted::of("hallo", false, &[], None, &ids(&[B])),
            Granted::default()
        );
    }

    #[test]
    fn tokens_name_users_once_in_order() {
        let parsed = parse(&format!("hi <@{A}> and <@{B}>, <@{A}> again"));
        assert_eq!(parsed.users, ids(&[A, B]));
        assert!(!parsed.everyone && !parsed.here);
        assert!(parse("<@not-a-uuid> <@").users.is_empty());
        assert!(parse(&format!("<@{A}")).users.is_empty());
        // An unclosed `<@` does not swallow the real token after it.
        assert_eq!(parse(&format!("x <@ y <@{A}>")).users, ids(&[A]));
        assert_eq!(parse(&format!("<@<@{A}> <@{B}>")).users, ids(&[A, B]));
    }

    #[test]
    fn everyone_and_here_stand_alone() {
        assert!(parse("@everyone look").everyone);
        assert!(parse("look, @everyone!").everyone);
        assert!(parse("(@everyone)").everyone);
        assert!(parse("@here.").here);
        assert!(!parse("mail me@everyone.org").everyone);
        assert!(!parse("@everyoneelse").everyone);
        assert!(!parse("@here_and_now").here);
        assert!(!parse("everyone").everyone);
        assert!(!parse("@@here").here);
        assert!(!parse("https://mastodon.social/@here").here);
        assert!(!parse("see https://example.org/?to=@everyone").everyone);
        assert!(!parse("mastodon.social/@here").here);
        assert!(parse("https://example.org @here").here);
    }

    /// A ping inside text the web client draws as a link is part of the
    /// link; anything it does not link is text and pings (#276).
    #[test]
    fn links_follow_the_web_client() {
        assert!(!parse("<https://example.org/?q=@here>").here);
        assert!(!parse("<mailto:x.@here>").here);
        assert!(!parse("https://x`c`@here").here);
        assert!(!parse("(https://example.org/@here)").here);
        // A link's own text is the link's, too (GEL-333).
        assert!(!parse("[@here](https://example.org/)").here);
        assert!(!parse("- [an @everyone](<https://example.org/>)").everyone);
        assert!(parse("[@here](javascript:alert(1))").here);
        assert!(parse("ftp://x/?q=@here").here);
        assert!(parse("https://x.org\"@here").here);
        assert!(parse("xhttps://x.org?q=@here").here);
        assert!(parse("https:// @here").here);
        // An escaped backtick opens no code.
        assert!(parse("\\`@here`").here);
    }

    #[test]
    fn escaped_mentions_are_text() {
        assert!(!parse(r"\@everyone").everyone);
        assert!(parse(r"\\@everyone").everyone);
        assert!(parse(&format!(r"\<@{A}>")).users.is_empty());
        assert_eq!(parse(&format!(r"\<@{A}> <@{B}>")).users, ids(&[B]));
    }

    #[test]
    fn code_mentions_nobody() {
        let parsed = parse(&format!("`<@{A}>` ```\n@everyone\n``` <@{B}> `@here`"));
        assert_eq!(parsed.users, ids(&[B]));
        assert!(!parsed.everyone && !parsed.here);
        // An unclosed backtick is text.
        assert!(parse("it`s @everyone").everyone);
        // Code directly next to a keyword does not glue words together.
        assert!(parse("`x`@here").here);
    }

    /// GEL-107: `<@&id>` names a role, apart from the users, once each in
    /// text order.
    #[test]
    fn role_tokens_name_roles_apart_from_users() {
        let parsed = parse(&format!("<@&{B}> hi <@{A}> <@&{A}> <@&{B}>"));
        assert_eq!(parsed.roles, ids(&[B, A]));
        assert_eq!(parsed.users, ids(&[A]));
        assert!(parse("<@&not-a-uuid> <@&").roles.is_empty());
        assert!(parse(&format!("<@&{A}")).roles.is_empty());
        assert!(parse(&format!("<@& {A}>")).roles.is_empty());
        // A broken role token does not swallow the real one after it.
        assert_eq!(parse(&format!("x <@& y <@&{A}>")).roles, ids(&[A]));
        assert_eq!(parse(&format!("<@&<@{A}> <@&{B}>")).users, ids(&[A]));
        assert_eq!(parse(&format!("<@&<@{A}> <@&{B}>")).roles, ids(&[B]));
        assert!(parse(&format!("<@&{A}>")).users.is_empty());
    }

    #[test]
    fn role_tokens_follow_the_text_rules() {
        // Escaped, in code or inside a link: text.
        assert!(parse(&format!(r"\<@&{A}>")).roles.is_empty());
        assert_eq!(parse(&format!(r"\\<@&{A}>")).roles, ids(&[A]));
        let parsed = parse(&format!("`<@&{A}>` ```\n<@&{B}>\n```"));
        assert!(parsed.roles.is_empty());
        assert_eq!(parse(&format!("(<@&{A}>)")).roles, ids(&[A]));
        // Next to a link exactly as a user token is.
        for around in [
            "https://example.org/{}",
            "<https://example.org/{}>",
            "x`c`{}",
        ] {
            let role = parse(&around.replace("{}", &format!("<@&{A}>"))).roles;
            let user = parse(&around.replace("{}", &format!("<@{A}>"))).users;
            assert_eq!(role, user, "{around}");
        }
    }

    /// A role mention adds holders beyond the named users; they are no
    /// `@here` of a message from before `here_users` was kept.
    #[test]
    fn granted_does_not_read_here_from_whom_a_role_reached() {
        let text = format!("@here <@&{B}>");
        assert_eq!(
            Granted::of(&text, false, &ids(&[A, B]), None, &[]),
            Granted::default()
        );
    }

    #[test]
    fn many_users_are_capped() {
        let text: String = (0..150u128)
            .map(|n| format!("<@{}> ", Uuid::from_u128(n + 1)))
            .collect();
        let parsed = parse(&text);
        assert_eq!(parsed.users.len(), MAX_USERS);
        assert!(parsed.capped);
        assert_eq!(parsed.named, 150);
    }

    /// GEL-154: the server limit counts distinct user and role tokens,
    /// before the cap; repeats, `@everyone`, `@here`, code and escapes do
    /// not count.
    #[test]
    fn named_counts_distinct_users_and_roles() {
        let parsed = parse(&format!(
            "<@{A}> <@{A}> <@{B}> <@&{A}> <@&{A}> @everyone @here `<@&{B}>` \\<@&{B}>"
        ));
        assert_eq!(parsed.named, 3);
        assert!(!parsed.capped);
        let roles: String = (0..=MAX_USERS as u128)
            .map(|n| format!("<@&{}> ", Uuid::from_u128(n + 1)))
            .collect();
        let parsed = parse(&format!("<@{A}> {roles}"));
        assert_eq!(parsed.named, MAX_USERS + 2);
        assert!(parsed.capped);
        let exactly: String = (0..MAX_USERS as u128)
            .map(|n| format!("<@{}> ", Uuid::from_u128(n + 1)))
            .collect();
        assert!(!parse(&exactly).capped);
    }
}
