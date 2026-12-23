//! PostgreSQL full-text search in one conversation, and in all of a server
//! or all of the caller's DMs (GEL-137), by words and by filters (GEL-141).
//! A forum (GEL-272) is searched through its posts, their titles included.

use std::collections::HashMap;
use std::str::FromStr;

use axum::{
    Router,
    extract::{Query, State},
    response::Json,
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use super::{
    Bound, Message, MessagePage, MessageRow, MessagingChannel, forwards, messaging_channel,
    replies::{self, Reader},
    resolve_bound,
    search_words::Words,
    validate::{self, Cursor},
};
use crate::{
    attachments,
    auth::session::CurrentUser,
    error::{ApiError, FieldErrors},
    forums::posts,
    knows::Knows,
    path::Id,
    previews,
    servers::{channel::ChannelKind, membership},
    state::AppState,
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/messages/search", get(in_channel))
        .route("/api/servers/{id}/messages/search", get(in_server))
        .route("/api/dms/messages/search", get(in_dms))
}

/// The most hits that are counted: one more stands for "over 1000".
const COUNTED: usize = 1001;
/// How many messages at the end the page starts from are looked through when
/// there are more hits than are counted.
const WINDOW: i64 = 5000;
/// The most posts a search finds by their title.
const TITLES: i64 = 25;

#[derive(Deserialize)]
struct SearchParams {
    q: Option<String>,
    author: Option<String>,
    mentions: Option<String>,
    /// Of `file`, `image`, `video` and `link`, with commas between.
    has: Option<String>,
    since: Option<String>,
    until: Option<String>,
    sort: Option<String>,
    before: Option<String>,
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Has {
    /// Any attachment.
    File,
    Image,
    Video,
    /// An http or https address in the text.
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Newest,
    Oldest,
}

struct Search {
    /// `None`: the filters alone.
    q: Option<String>,
    author: Option<Uuid>,
    mentions: Option<Uuid>,
    /// All of these.
    has: Vec<Has>,
    /// From this moment on.
    since: Option<DateTime<Utc>>,
    /// Up to this moment, without it.
    until: Option<DateTime<Utc>>,
    sort: Sort,
    /// The last hit already shown: in the order of `sort` the page starts
    /// behind it.
    cursor: Option<Cursor>,
    limit: i64,
}

impl SearchParams {
    fn checked(self) -> Result<Search, ApiError> {
        let mut fields = FieldErrors::new();
        let author = parsed(self.author, "author", &mut fields);
        let mentions = parsed(self.mentions, "mentions", &mut fields);
        let since = parsed(self.since, "since", &mut fields);
        let until = parsed(self.until, "until", &mut fields);
        let has = has(self.has.as_deref().unwrap_or_default(), &mut fields);
        let filtered = author.is_some()
            || mentions.is_some()
            || since.is_some()
            || until.is_some()
            || !has.is_empty();
        let q = self.q.as_deref().unwrap_or_default().trim();
        if q.is_empty() && !filtered && fields.is_empty() {
            fields.insert("q", "required");
        } else if q.chars().count() > 200 {
            fields.insert("q", "too_long");
        } else if q.chars().any(char::is_control) {
            // Postgres refuses NUL in text, which would answer 500.
            fields.insert("q", "invalid");
        }
        let sort = match self.sort.as_deref() {
            None | Some("newest") => Sort::Newest,
            Some("oldest") => Sort::Oldest,
            Some(_) => {
                fields.insert("sort", "invalid");
                Sort::Newest
            }
        };
        let limit = validate::limit(self.limit, &mut fields);
        let before = validate::cursor(self.before.as_deref(), "before", &mut fields);
        let after = validate::cursor(self.after.as_deref(), "after", &mut fields);
        let cursor = match sort {
            Sort::Newest if after.is_some() => {
                fields.insert("after", "invalid");
                None
            }
            Sort::Oldest if before.is_some() => {
                fields.insert("before", "invalid");
                None
            }
            Sort::Newest => before,
            Sort::Oldest => after,
        };
        validate::finish(fields)?;
        Ok(Search {
            q: (!q.is_empty()).then(|| q.to_owned()),
            author,
            mentions,
            has,
            since,
            until,
            sort,
            cursor,
            limit: limit.expect("validated limit"),
        })
    }
}

/// An optional parameter; an empty one counts as left out.
fn parsed<T: FromStr>(
    raw: Option<String>,
    field: &'static str,
    fields: &mut FieldErrors,
) -> Option<T> {
    let raw = raw.filter(|raw| !raw.is_empty())?;
    let value = raw.parse().ok();
    if value.is_none() {
        fields.insert(field, "invalid");
    }
    value
}

fn has(raw: &str, fields: &mut FieldErrors) -> Vec<Has> {
    let mut all = Vec::new();
    for word in raw.split(',').filter(|word| !word.is_empty()) {
        let one = match word {
            "file" => Has::File,
            "image" => Has::Image,
            "video" => Has::Video,
            "link" => Has::Link,
            _ => {
                fields.insert("has", "invalid");
                continue;
            }
        };
        if !all.contains(&one) {
            all.push(one);
        }
    }
    all
}

#[derive(Serialize)]
struct SearchPage {
    #[serde(flatten)]
    page: MessagePage,
    /// How many messages the search finds, on its first page: 1001 stands
    /// for more than 1000.
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<usize>,
    /// The words of these messages and titles that the search matched, in
    /// lower case.
    matched: Vec<String>,
    /// The posts whose title has the words, the last active first, on the
    /// first page of a search whose filters a title can meet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    posts: Vec<posts::Card>,
    /// The posts that hold some of `messages`, by channel id.
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    places: HashMap<Uuid, Place>,
}

#[derive(Serialize, FromRow)]
struct Place {
    #[serde(skip)]
    id: Uuid,
    forum_id: Uuid,
    title: String,
}

async fn in_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    knows: Knows,
    Query(params): Query<SearchParams>,
) -> Result<Json<SearchPage>, ApiError> {
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let reader = access.reader(user.id);
    let search = params.checked()?;
    if let MessagingChannel::Server { channel, .. } = &access
        && channel.kind == ChannelKind::Forum
    {
        knows.require_forums()?;
        let page = in_forums(&state.db, Vec::new(), &[channel_id], &search, reader).await?;
        return Ok(told(page, knows));
    }
    let page = across(&state.db, &[channel_id], &[], &search, reader).await?;
    Ok(told(page, knows))
}

/// The hits in `channels` and in the posts of `forums`, all of which
/// `reader` reads, and the posts whose title is one.
async fn in_forums(
    db: &PgPool,
    mut channels: Vec<Uuid>,
    forums: &[Uuid],
    search: &Search,
    reader: Reader,
) -> Result<Json<SearchPage>, ApiError> {
    if !forums.is_empty() {
        let posts: Vec<Uuid> =
            sqlx::query_scalar("SELECT channel_id FROM posts WHERE forum_id = ANY($1)")
                .bind(forums)
                .fetch_all(db)
                .await?;
        channels.extend(posts);
    }
    let mut found = across(db, &channels, &[], search, reader).await?;
    if forums.is_empty() {
        return Ok(found);
    }
    let within: Vec<Uuid> = found.page.messages.iter().map(|m| m.channel_id).collect();
    let places: Vec<Place> = sqlx::query_as(
        "SELECT id, parent_id AS forum_id, name AS title FROM channels \
         WHERE id = ANY($1) AND parent_id IS NOT NULL",
    )
    .bind(&within)
    .fetch_all(db)
    .await?;
    found.places = places.into_iter().map(|place| (place.id, place)).collect();
    titled(db, forums, search, reader, &mut found).await?;
    Ok(found)
}

/// Puts the posts of `forums` whose title has the words on the first page of
/// a search that asks for nothing only a message has.
async fn titled(
    db: &PgPool,
    forums: &[Uuid],
    search: &Search,
    reader: Reader,
    found: &mut SearchPage,
) -> Result<(), ApiError> {
    let Some(q) = &search.q else {
        return Ok(());
    };
    if search.cursor.is_some() || search.mentions.is_some() || !search.has.is_empty() {
        return Ok(());
    }
    let words = Words::read(db, q).await?;
    let mut sql = QueryBuilder::new(
        "SELECT p.channel_id FROM channels c JOIN posts p ON p.channel_id = c.id \
         WHERE c.kind = 'post' AND p.forum_id = ANY(",
    );
    sql.push_bind(forums).push(") AND ");
    words.push(&mut sql, "c.name");
    for (condition, at) in [
        (" AND p.created_at >= ", reader.from),
        (" AND p.created_at >= ", search.since),
        (" AND p.created_at < ", search.until),
    ] {
        if let Some(at) = at {
            sql.push(condition).push_bind(at);
        }
    }
    if let Some(author) = search.author {
        sql.push(" AND p.author_id = ").push_bind(author);
    }
    sql.push(" ORDER BY p.last_activity_at DESC, p.channel_id LIMIT ")
        .push_bind(TITLES);
    let ids: Vec<Uuid> = sql.build_query_scalar().fetch_all(db).await?;
    if ids.is_empty() {
        return Ok(());
    }
    found.posts = posts::cards(db, reader, &ids).await?;
    let titles = found.posts.iter().map(posts::Card::title);
    let mut matched = words.matched_in(db, titles).await?;
    matched.retain(|word| !found.matched.contains(word));
    found.matched.append(&mut matched);
    Ok(())
}

/// Every channel of the server the caller sees, the chats of its voice
/// channels and the posts of its forums included.
async fn in_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    knows: Knows,
    Query(params): Query<SearchParams>,
) -> Result<Json<SearchPage>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    let visible: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, kind='forum' FROM channels
         WHERE server_id=$1 AND parent_id IS NULL AND channel_visible_to(id,$2)",
    )
    .bind(server_id)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let reader = Reader {
        id: user.id,
        from: member.history_from(),
    };
    let of_kind = |forum: bool| {
        let of_kind = visible.iter().filter(move |(_, is)| *is == forum);
        of_kind.map(|(id, _)| *id).collect::<Vec<Uuid>>()
    };
    let forums = if knows.forums {
        of_kind(true)
    } else {
        Vec::new()
    };
    let search = params.checked()?;
    let page = in_forums(&state.db, of_kind(false), &forums, &search, reader).await?;
    Ok(told(page, knows))
}

/// The caller's DMs as their list shows them: a request someone sent them is
/// not among them until they accept it. Their groups too, each from when
/// they joined it (GEL-311).
async fn in_dms(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    Query(params): Query<SearchParams>,
) -> Result<Json<SearchPage>, ApiError> {
    let rows: Vec<(Uuid, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT c.id, CASE WHEN c.kind='group' THEN me.joined_at END
         FROM channels c JOIN channel_members me ON me.channel_id=c.id
         WHERE me.user_id=$1
           AND ((c.kind='dm' AND (c.dm_request_by IS NULL OR c.dm_request_by=$1))
                OR c.kind='group')",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let channels: Vec<Uuid> = rows.iter().map(|(id, _)| *id).collect();
    let joined: Vec<(Uuid, DateTime<Utc>)> = rows
        .into_iter()
        .filter_map(|(id, joined_at)| Some((id, joined_at?)))
        .collect();
    let reader = Reader {
        id: user.id,
        from: None,
    };
    let page = across(&state.db, &channels, &joined, &params.checked()?, reader).await?;
    Ok(told(page, knows))
}

/// The hits as the caller's client is told them ([`forwards::tell`]).
fn told(mut page: Json<SearchPage>, knows: Knows) -> Json<SearchPage> {
    forwards::tell(&mut page.page.messages, knows);
    page
}

/// The newest messages of `channel` before `before` with a link in the text
/// `reader` reads: what `has=link` finds.
pub(super) async fn with_link(
    db: &PgPool,
    channel: Uuid,
    reader: Reader,
    before: Option<Cursor>,
    limit: i64,
) -> Result<MessagePage, ApiError> {
    let search = Search {
        q: None,
        author: None,
        mentions: None,
        has: vec![Has::Link],
        since: None,
        until: None,
        sort: Sort::Newest,
        cursor: before,
        limit,
    };
    Ok(across(db, &[channel], &[], &search, reader).await?.0.page)
}

/// The condition that `reader` reads the words in message `m`: an author who
/// edited a message for themselves (GEL-21) finds their own text, not the one
/// others read. The texts are two sides, so that each can use its index.
fn push_words(sql: &mut QueryBuilder<Postgres>, words: &Words, reader: Reader, own: bool) {
    let (is, author, column) = if own {
        ("NOT NULL AND", "=", "m.sender_only_content")
    } else {
        ("NULL OR", "<>", "m.content")
    };
    sql.push(format_args!(
        "(m.sender_only_content IS {is} m.author_id {author} "
    ));
    sql.push_bind(reader.id).push(") AND ");
    words.push(sql, column);
}

/// The groups among the searched channels, each with when the caller joined
/// it (GEL-311): what was written there before is not theirs to find.
type Joined = [(Uuid, DateTime<Utc>)];

/// The other conditions that message `m` is a hit in `channels`.
fn push_filters(
    sql: &mut QueryBuilder<Postgres>,
    channels: &[Uuid],
    joined: &Joined,
    search: &Search,
    reader: Reader,
) {
    sql.push("m.channel_id = ANY(").push_bind(channels.to_vec());
    sql.push(") AND (NOT m.sender_only OR m.author_id = ");
    sql.push_bind(reader.id).push(")");
    if let Some(from) = reader.from {
        sql.push(" AND m.created_at >= ").push_bind(from);
    }
    if !joined.is_empty() {
        let (groups, starts): (Vec<Uuid>, Vec<DateTime<Utc>>) = joined.iter().copied().unzip();
        sql.push(" AND NOT EXISTS (SELECT 1 FROM unnest(")
            .push_bind(groups)
            .push("::uuid[], ")
            .push_bind(starts)
            .push(
                "::timestamptz[]) AS j(channel_id, joined_at) \
                 WHERE j.channel_id = m.channel_id AND m.created_at < j.joined_at)",
            );
    }
    if let Some(author) = search.author {
        sql.push(" AND m.author_id = ").push_bind(author);
    }
    if let Some(mentioned) = search.mentions {
        sql.push(" AND m.mentions <> '{}' AND m.mentions @> ARRAY[");
        sql.push_bind(mentioned).push("]");
        // Nobody else learns of a hidden mention (GEL-43).
        if mentioned != reader.id {
            sql.push(" AND ").push_bind(mentioned);
            sql.push(" <> ALL(m.hidden_mentions)");
        }
    }
    for has in &search.has {
        let content_type = match has {
            Has::File => "%",
            Has::Image => "image/%",
            Has::Video => "video/%",
            Has::Link => {
                sql.push(" AND CASE WHEN m.author_id = ")
                    .push_bind(reader.id);
                sql.push(
                    " THEN COALESCE(m.sender_only_content, m.content) ELSE m.content END
                     ~* 'https?://[^[:space:]]'",
                );
                continue;
            }
        };
        sql.push(
            " AND EXISTS (SELECT 1 FROM attachments a
                          WHERE a.message_id = m.id AND a.content_type LIKE ",
        );
        sql.push_bind(content_type).push(")");
    }
}

type At = (DateTime<Utc>, Uuid);

/// The bounds of the page in time, for message `m`.
fn push_bounds(sql: &mut QueryBuilder<Postgres>, search: &Search, cursor: Option<At>) {
    if let Some(since) = search.since {
        sql.push(" AND m.created_at >= ").push_bind(since);
    }
    if let Some(until) = search.until {
        sql.push(" AND m.created_at < ").push_bind(until);
    }
    if let Some((at, id)) = cursor {
        sql.push(match search.sort {
            Sort::Newest => " AND (m.created_at, m.id) < (",
            Sort::Oldest => " AND (m.created_at, m.id) > (",
        });
        sql.push_bind(at).push(", ").push_bind(id).push(")");
    }
}

/// Planned for its own values: a plan for any word is a bad one for most.
async fn hits(db: &PgPool, sql: &mut QueryBuilder<Postgres>) -> Result<Vec<At>, ApiError> {
    Ok(sql
        .build_query_as::<At>()
        .persistent(false)
        .fetch_all(db)
        .await?)
}

/// The hits in `channels`, all of which `reader` reads, in a group of
/// `joined` only since they joined it.
async fn across(
    db: &PgPool,
    channels: &[Uuid],
    joined: &Joined,
    search: &Search,
    reader: Reader,
) -> Result<Json<SearchPage>, ApiError> {
    let words = match &search.q {
        Some(q) => Some(Words::read(db, q).await?),
        None => None,
    };
    let cursor = match search.cursor {
        Some(cursor) => Some(match search.sort {
            Sort::Newest => resolve_bound(db, channels, cursor, Bound::Before, "before").await?,
            Sort::Oldest => resolve_bound(db, channels, cursor, Bound::After, "after").await?,
        }),
        None => None,
    };
    let query = HitQuery {
        channels,
        joined,
        search,
        words: words.as_ref(),
        reader,
        cursor,
    };

    // Any hits up to the count: for most searches that is all of them.
    let mut sql = QueryBuilder::new("");
    query.push_all(&mut sql);
    sql.push(" LIMIT ").push_bind(COUNTED as i64);
    let mut found = hits(db, &mut sql).await?;
    let total = search.cursor.is_none().then_some(found.len());
    let take = search.limit as usize + 1;
    if found.len() < COUNTED {
        found.sort_unstable();
        if search.sort == Sort::Newest {
            found.reverse();
        }
        found.truncate(take);
    } else {
        found = query.first_of_many(db).await?;
    }

    let has_more = found.len() == take;
    found.truncate(search.limit as usize);
    let ids: Vec<Uuid> = found.into_iter().map(|(_, id)| id).collect();
    let messages = read(db, &ids, joined, reader).await?;
    let matched = match &words {
        Some(words) => {
            let texts = messages.iter().map(|m| m.content.as_str());
            words.matched_in(db, texts).await?
        }
        None => Vec::new(),
    };
    Ok(Json(SearchPage {
        page: MessagePage { messages, has_more },
        total,
        matched,
        posts: Vec::new(),
        places: HashMap::new(),
    }))
}

struct HitQuery<'a> {
    channels: &'a [Uuid],
    joined: &'a Joined,
    search: &'a Search,
    words: Option<&'a Words>,
    reader: Reader,
    cursor: Option<At>,
}

impl HitQuery<'_> {
    /// Selects every hit past the bounds. One half per text and not an `OR`
    /// of both: what the index found is then not worked out again for each
    /// hit, 20 µs each.
    fn push_all(&self, sql: &mut QueryBuilder<Postgres>) {
        let texts: &[bool] = if self.words.is_some() {
            &[false, true]
        } else {
            &[false]
        };
        for own in texts {
            if *own {
                sql.push(" UNION ALL ");
            }
            sql.push("SELECT m.created_at, m.id FROM messages m WHERE ");
            push_filters(sql, self.channels, self.joined, self.search, self.reader);
            push_bounds(sql, self.search, self.cursor);
            if let Some(words) = self.words {
                sql.push(" AND ");
                push_words(sql, words, self.reader, *own);
            }
        }
    }

    /// The first page of a search with many hits, and one hit more: from the
    /// messages next to the bound if they have that many, else from all.
    async fn first_of_many(&self, db: &PgPool) -> Result<Vec<At>, ApiError> {
        let order = match self.search.sort {
            Sort::Newest => " ORDER BY m.created_at DESC, m.id DESC LIMIT ",
            Sort::Oldest => " ORDER BY m.created_at, m.id LIMIT ",
        };
        let take = self.search.limit + 1;
        let mut sql = QueryBuilder::new(
            "SELECT m.created_at, m.id FROM (SELECT * FROM messages m WHERE true",
        );
        if let [channel] = self.channels {
            sql.push(" AND m.channel_id = ").push_bind(*channel);
        }
        push_bounds(&mut sql, self.search, self.cursor);
        sql.push(order).push_bind(WINDOW).push(") m WHERE ");
        push_filters(
            &mut sql,
            self.channels,
            self.joined,
            self.search,
            self.reader,
        );
        if let Some(words) = self.words {
            sql.push(" AND ((");
            push_words(&mut sql, words, self.reader, false);
            sql.push(") OR (");
            push_words(&mut sql, words, self.reader, true);
            sql.push("))");
        }
        sql.push(order).push_bind(take);
        let found = hits(db, &mut sql).await?;
        if found.len() as i64 == take {
            return Ok(found);
        }
        // Without the materialized list the planner walks the messages in
        // order of time: 1.9 s among 1 million for a word that was common
        // only long ago.
        let mut sql = QueryBuilder::new("WITH m AS MATERIALIZED (");
        self.push_all(&mut sql);
        sql.push(") SELECT m.created_at, m.id FROM m");
        sql.push(order).push_bind(take);
        hits(db, &mut sql).await
    }
}

/// The messages `ids`, oldest first, quotes as `reader` reads them in each
/// channel.
async fn read(
    db: &PgPool,
    ids: &[Uuid],
    joined: &Joined,
    reader: Reader,
) -> Result<Vec<Message>, ApiError> {
    let rows: Vec<MessageRow> = sqlx::query_as(concat!(
        "SELECT ",
        message_columns!("2"),
        " FROM messages m JOIN users u ON u.id = m.author_id
          WHERE m.id = ANY($1) ORDER BY m.created_at, m.id"
    ))
    .bind(ids)
    .bind(reader.id)
    .fetch_all(db)
    .await?;
    let mut messages: Vec<Message> = rows.into_iter().map(Message::from).collect();
    attachments::for_messages(db, &mut messages).await?;
    replies::for_messages(db, &mut messages, Some(reader)).await?;
    for message in &mut messages {
        if let Some(reply) = &mut message.reply
            && let Some((_, joined_at)) = joined.iter().find(|(id, _)| *id == message.channel_id)
        {
            reply.read_by(Reader {
                id: reader.id,
                from: Some(*joined_at),
            });
        }
    }
    previews::for_messages(db, &mut messages).await?;
    Ok(messages)
}
