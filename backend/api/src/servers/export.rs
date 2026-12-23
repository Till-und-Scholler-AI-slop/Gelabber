//! A server as its owner takes it along in their data export (GEL-331): its
//! layout, roles and settings. Nothing of the other members is in it, not
//! even their ids: a channel only says how many single members it is opened
//! to.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::channel::{self, AudioQuality, Category, Channel, ChannelKind};
use super::content_warning::ContentWarning;
use super::permissions::Permissions;
use super::roles::{self, Role};
use super::rules::{self, Rules};
use super::safety::Safety;
use super::template::{self, Template};
use super::welcome::{self, Welcome};
use super::{DefaultLevel, ServerRow, server_columns};
use crate::error::ApiError;
use crate::forums::tags::Tag;
use crate::messages::tokens::{self, Token};

/// One `servers/{id}.json` of the archive.
#[derive(Debug, Serialize)]
pub struct OwnedServer {
    id: Uuid,
    name: String,
    created_at: DateTime<Utc>,
    settings: Settings,
    /// The template link (GEL-142); `null` without one.
    template: Option<Template>,
    roles: Vec<Role>,
    categories: Vec<Category>,
    channels: Vec<OwnedChannel>,
}

#[derive(Debug, Serialize)]
struct Settings {
    icon_url: Option<String>,
    banner_url: Option<String>,
    description: String,
    default_notify_level: DefaultLevel,
    afk_channel_id: Option<Uuid>,
    afk_timeout_s: i32,
    system_channel_id: Option<Uuid>,
    welcome: Option<Welcome>,
    rules: Option<Rules>,
    /// What every member may do ("Alle Mitglieder").
    member_permissions: Permissions,
    mention_limit: Option<u8>,
    blocked_name_words: Vec<String>,
    wait_minutes: Option<i32>,
    min_account_age_days: Option<i32>,
    join_approval: bool,
    join_request_prompt: Option<String>,
    join_message_required: bool,
    /// Marked "18+".
    adult: bool,
    /// The accent colour it suggests to its members.
    accent: Option<String>,
    /// The entry in the directory; `null` when the form was never saved.
    directory: Option<Directory>,
}

#[derive(Debug, Serialize, FromRow)]
struct Directory {
    listed: bool,
    language: String,
    topic: Option<String>,
    join_mode: String,
    tag: Option<String>,
    tag_emoji: Option<String>,
}

#[derive(Debug, Serialize)]
struct OwnedChannel {
    id: Uuid,
    category_id: Option<Uuid>,
    name: String,
    kind: ChannelKind,
    created_at: DateTime<Utc>,
    limited: bool,
    role_ids: Vec<Uuid>,
    /// How many single members a limited channel is opened to.
    single_members: usize,
    send_limited: bool,
    send_role_ids: Vec<Uuid>,
    user_limit: Option<i16>,
    audio_quality: AudioQuality,
    /// Whom it mentions stands as "@…".
    topic: Option<String>,
    content_warning: Option<ContentWarning>,
    /// A forum's (GEL-272); absent elsewhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    forum: Option<OwnedForum>,
}

#[derive(Debug, Serialize)]
struct OwnedForum {
    require_tag: bool,
    tags: Vec<Tag>,
}

fn without_members(topic: &str) -> String {
    tokens::replace(topic, |token| {
        matches!(token, Token::User(_)).then(|| "@…".to_owned())
    })
}

impl From<Channel> for OwnedChannel {
    fn from(channel: Channel) -> Self {
        Self {
            id: channel.id,
            category_id: channel.category_id,
            name: channel.name,
            kind: channel.kind,
            created_at: channel.created_at,
            limited: channel.limited,
            role_ids: channel.role_ids,
            single_members: channel.member_ids.len(),
            send_limited: channel.send_limited,
            send_role_ids: channel.send_role_ids,
            user_limit: channel.user_limit,
            audio_quality: channel.audio_quality,
            topic: channel.topic.as_deref().map(without_members),
            content_warning: channel.content_warning,
            forum: (channel.kind == ChannelKind::Forum).then_some(OwnedForum {
                require_tag: channel.require_tag,
                tags: channel.tags.0,
            }),
        }
    }
}

/// The servers the person owns, oldest first, blocked ones included.
pub async fn owned_by(db: &PgPool, user_id: Uuid) -> Result<Vec<Uuid>, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT id FROM servers WHERE owner_id = $1 ORDER BY created_at, id")
            .bind(user_id)
            .fetch_all(db)
            .await?,
    )
}

/// One server of `owner_id`; `None` when it was deleted or handed over
/// meanwhile.
pub async fn load(
    db: &PgPool,
    owner_id: Uuid,
    server_id: Uuid,
) -> Result<Option<OwnedServer>, ApiError> {
    let server: Option<ServerRow> = sqlx::query_as(concat!(
        "SELECT ",
        server_columns!(),
        " FROM servers s WHERE s.id = $1 AND s.owner_id = $2"
    ))
    .bind(server_id)
    .bind(owner_id)
    .fetch_optional(db)
    .await?;
    let Some(server) = server else {
        return Ok(None);
    };
    let directory: Option<Directory> = sqlx::query_as(
        "SELECT listed, language, topic, join_mode, tag, tag_emoji FROM server_listings \
         WHERE server_id = $1",
    )
    .bind(server_id)
    .fetch_optional(db)
    .await?;
    let safety = Safety::load(db, server_id).await?;
    let channels = channel::list_channels(db, server_id).await?;
    Ok(Some(OwnedServer {
        id: server.id,
        name: server.name,
        created_at: server.created_at,
        settings: Settings {
            icon_url: server.icon_url,
            banner_url: server.banner_url,
            description: server.description,
            default_notify_level: server.default_notify_level,
            afk_channel_id: server.afk_channel_id,
            afk_timeout_s: server.afk_timeout_s,
            system_channel_id: server.system_channel_id,
            welcome: welcome::load(db, server_id).await?,
            rules: rules::load(db, server_id).await?,
            member_permissions: server.member_permissions,
            mention_limit: safety.mention_limit,
            blocked_name_words: safety.blocked_name_words,
            wait_minutes: safety.wait_minutes,
            min_account_age_days: safety.min_account_age_days,
            join_approval: server.join_approval,
            join_request_prompt: server.join_request_prompt,
            join_message_required: server.join_message_required,
            adult: server.adult,
            accent: server.accent,
            directory,
        },
        template: template::of_server(db, server_id).await?,
        roles: roles::list(db, server_id).await?,
        categories: channel::list_categories(db, server_id).await?,
        channels: channels.into_iter().map(OwnedChannel::from).collect(),
    }))
}
