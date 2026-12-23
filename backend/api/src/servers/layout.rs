//! A server's structure on its own (GEL-142): what members may do, the
//! roles, the categories and the channels, with who sees them and who writes
//! or speaks there. Every new server is made from one ([`Layout::build`]): a
//! starter layout ([`crate::i18n::layouts`]) or the snapshot behind a
//! template link ([`super::template`]).
//!
//! It names no server, member, message or id: roles and categories go by
//! their place in the list, and what a topic names by its id goes by its
//! name ([`topic_without_ids`]). A forum comes without its posts. Single members a channel is opened to are left
//! out, so a channel for them alone stays limited, to nobody.
//!
//! A snapshot can be older than the server that reads it. [`Layout::parse`]
//! is the only way from stored JSON to a layout: it drops flags it does not
//! know and holds everything else to today's rules.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::{ApiError, FieldErrors};
use crate::forums::tags;
use crate::i18n::{Locale, Starter};
use crate::messages::tokens::{self, Token};

use super::channel::{self, AudioQuality, ChannelKind};
use super::content_warning::ContentWarning;
use super::permissions::{Permission, Permissions};
use super::{ServerRow, roles, validate};

/// The shape of [`Layout`]. A change old snapshots cannot be read with takes
/// a new number and a migration of `server_templates.snapshot`.
const VERSION: u32 = 1;
/// The most categories and channels a layout has together. A server itself
/// has no limit, but one request makes all of these.
pub const PLACES_MAX: usize = 500;

/// Its JSON is what clients preview, too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    version: u32,
    /// What every member may do; never `administrator`.
    #[serde(deserialize_with = "known_flags")]
    member_permissions: Permissions,
    /// Highest first.
    roles: Vec<Role>,
    categories: Vec<Category>,
    channels: Vec<Channel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    pub color: String,
    pub color2: Option<String>,
    pub icon: Option<String>,
    pub description: Option<String>,
    #[serde(deserialize_with = "known_flags")]
    pub permissions: Permissions,
    pub hoist: bool,
    pub mentionable: bool,
    pub self_assignable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<Starter>,
    #[serde(flatten)]
    pub access: Access,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<Starter>,
    pub kind: ChannelKind,
    /// Its place in [`Layout::categories`].
    pub category: Option<usize>,
    pub user_limit: Option<i16>,
    pub audio_quality: AudioQuality,
    /// Missing from a snapshot of before v0.31 (GEL-186), as from one of a
    /// channel without a topic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// Missing from a snapshot of before v0.32 (GEL-264), as from one of a
    /// channel without a warning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_warning: Option<ContentWarning>,
    /// Of a forum (GEL-272), as its tags; absent elsewhere.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_tag: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Tag>,
    #[serde(flatten)]
    pub access: Access,
}

/// A forum's tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub emoji: Option<String>,
}

/// Who sees a category or channel and who writes or speaks there: `None` is
/// everyone, a list the holders of those roles, by their place in
/// [`Layout::roles`]. The owner and administrators always may; with an empty
/// list, only they.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub seen_by: Option<Vec<usize>>,
    pub talk_by: Option<Vec<usize>>,
}

impl Access {
    fn lists(&self) -> impl Iterator<Item = &Vec<usize>> {
        [&self.seen_by, &self.talk_by].into_iter().flatten()
    }
}

/// `topic` for a server without this one's channels, roles, members and
/// emoji: each goes by its name in `names`, one of the server's emoji as
/// `:name:`, and a member, whom a layout does not name, as "@…". Names can be
/// longer than the ids they replace, so the end may be cut.
fn topic_without_ids(topic: &str, names: &HashMap<Uuid, String>) -> String {
    let named = tokens::replace(topic, |token| match token {
        Token::Channel(id) => Some(names.get(&id).map_or("#…", String::as_str).to_owned()),
        Token::Role(id) => Some(names.get(&id).map_or("@…", String::as_str).to_owned()),
        Token::User(_) => Some("@…".to_owned()),
        Token::Emoji { name, .. } => Some(format!(":{name}:")),
        Token::Time(_) => None,
    });
    named.chars().take(validate::TOPIC_MAX).collect()
}

/// A flag set by name without the names this server does not know: a
/// snapshot may be older or newer than it.
fn known_flags<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Permissions, D::Error> {
    Ok(Vec::<String>::deserialize(deserializer)?
        .iter()
        .filter_map(|name| Permission::from_name(name))
        .fold(Permissions::NONE, Permissions::with))
}

impl Layout {
    /// A layout whose members may do what a fresh server's may.
    pub(crate) fn new(roles: Vec<Role>, categories: Vec<Category>, channels: Vec<Channel>) -> Self {
        Self {
            version: VERSION,
            member_permissions: Permissions::DEFAULT_MEMBER,
            roles,
            categories,
            channels,
        }
    }

    /// The server as it stands. Run it under the server's lock, or a role
    /// can go between the reads.
    pub async fn of_server(db: &mut PgConnection, server: &ServerRow) -> Result<Self, ApiError> {
        let roles = roles::list(&mut *db, server.id).await?;
        let categories = channel::list_categories(&mut *db, server.id).await?;
        let channels = channel::list_channels(&mut *db, server.id).await?;
        let names = channels
            .iter()
            .map(|channel| (channel.id, format!("#{}", channel.name)))
            .chain(
                roles
                    .iter()
                    .map(|role| (role.id, format!("@{}", role.name))),
            )
            .collect();
        let list = |limited: bool, ids: &[Uuid]| {
            limited.then(|| {
                (0..roles.len())
                    .filter(|&place| ids.contains(&roles[place].id))
                    .collect()
            })
        };
        Ok(Self {
            version: VERSION,
            member_permissions: server.member_permissions,
            channels: channels
                .into_iter()
                .map(|channel| Channel {
                    category: categories
                        .iter()
                        .position(|category| Some(category.id) == channel.category_id),
                    access: Access {
                        seen_by: list(channel.limited, &channel.role_ids),
                        talk_by: list(channel.send_limited, &channel.send_role_ids),
                    },
                    topic: channel.topic.map(|topic| topic_without_ids(&topic, &names)),
                    name: channel.name,
                    starter_key: channel.starter_key,
                    kind: channel.kind,
                    user_limit: channel.user_limit,
                    audio_quality: channel.audio_quality,
                    content_warning: channel.content_warning,
                    require_tag: channel.require_tag,
                    tags: channel
                        .tags
                        .0
                        .into_iter()
                        .map(|tag| Tag {
                            name: tag.name,
                            emoji: tag.emoji,
                        })
                        .collect(),
                })
                .collect(),
            categories: categories
                .iter()
                .map(|category| Category {
                    name: category.name.clone(),
                    starter_key: category.starter_key,
                    access: Access {
                        seen_by: list(category.limited, &category.role_ids),
                        talk_by: list(category.send_limited, &category.send_role_ids),
                    },
                })
                .collect(),
            roles: roles
                .iter()
                .map(|role| Role {
                    name: role.name.clone(),
                    color: role.color.clone(),
                    color2: role.color2.clone(),
                    icon: role.icon.clone(),
                    description: role.description.clone(),
                    permissions: role.permissions,
                    hoist: role.hoist,
                    mentionable: role.mentionable,
                    self_assignable: role.self_assignable,
                })
                .collect(),
        })
    }

    /// What a client that does not know forums reads of it
    /// ([`crate::knows`], remove in v0.33).
    pub fn without_forums(mut self) -> Self {
        self.channels.retain(|channel| !channel.kind.holds_posts());
        self
    }

    /// A stored snapshot, if this server would still make it.
    pub fn parse(snapshot: Value) -> Option<Self> {
        serde_json::from_value::<Self>(snapshot).ok()?.check().ok()
    }

    /// The layout under today's rules, names in their normal form; else
    /// `too_many` or `invalid`.
    pub fn check(mut self) -> Result<Self, &'static str> {
        if self.roles.len() > validate::ROLES_MAX
            || self.categories.len() + self.channels.len() > PLACES_MAX
        {
            return Err("too_many");
        }
        let mut errors = FieldErrors::new();
        let mut names = BTreeSet::new();
        for role in &mut self.roles {
            if let Some(name) = validate::role_name(&role.name, &mut errors) {
                role.name = name;
            }
            let color = validate::role_color(Some(&role.color), &mut errors);
            if let Some(color2) = &role.color2
                && !(validate::role_color2(color2, &mut errors)
                    .flatten()
                    .is_some()
                    && color.is_some_and(|color| validate::gradient_fits(color, color2)))
            {
                errors.insert("color2", "invalid");
            }
            if let Some(icon) = &role.icon {
                role.icon = validate::role_icon(icon, &mut errors)
                    .flatten()
                    .map(str::to_owned);
            }
            if let Some(description) = &role.description {
                role.description = validate::role_description(description, &mut errors).flatten();
            }
            if role.self_assignable && role.permissions != Permissions::NONE {
                errors.insert("self_assignable", "permissions");
            }
            if !names.insert(role.name.to_lowercase()) {
                errors.insert("name", "taken");
            }
        }
        for category in &mut self.categories {
            if let Some(name) = validate::name(&category.name, &mut errors) {
                category.name = name;
            }
        }
        for channel in &mut self.channels {
            match channel.kind {
                ChannelKind::Text | ChannelKind::Voice => {
                    if channel.require_tag || !channel.tags.is_empty() {
                        return Err("invalid");
                    }
                }
                ChannelKind::Forum | ChannelKind::Media => {
                    check_tags(&mut channel.tags, &mut errors);
                }
                ChannelKind::Dm | ChannelKind::Group | ChannelKind::Post => {
                    return Err("invalid");
                }
            }
            if let Some(name) = validate::channel_name(&channel.name, channel.kind, &mut errors) {
                channel.name = name;
            }
            validate::user_limit(channel.user_limit.map(i64::from), channel.kind, &mut errors);
            if channel.audio_quality != AudioQuality::default() {
                let quality = Some(channel.audio_quality.name());
                validate::audio_quality(quality, channel.kind, &mut errors);
            }
            channel.topic = validate::topic(channel.topic.as_deref(), &mut errors).flatten();
        }
        let sound = errors.is_empty()
            && self.version == VERSION
            && !self.member_permissions.contains(Permission::Administrator)
            && self.starters_fit()
            && self.places_exist();
        if sound { Ok(self) } else { Err("invalid") }
    }

    /// Each starter key stands at most once, on what a new server has it on.
    fn starters_fit(&self) -> bool {
        let categories = self.categories.iter().filter_map(|c| c.starter_key);
        let channels = self
            .channels
            .iter()
            .filter_map(|c| Some((c.starter_key?, c.kind)));
        let mut seen = Vec::new();
        let mut once = |starter: Starter| {
            let new = !seen.contains(&starter);
            seen.push(starter);
            new
        };
        categories.into_iter().all(|starter| {
            matches!(starter, Starter::TextChannels | Starter::VoiceChannels) && once(starter)
        }) && channels.into_iter().all(|(starter, kind)| {
            matches!(
                (starter, kind),
                (Starter::General, ChannelKind::Text) | (Starter::LivingRoom, ChannelKind::Voice)
            ) && once(starter)
        })
    }

    /// Every role and category that something names is in the layout, and no
    /// list names a role twice.
    fn places_exist(&self) -> bool {
        let access = self
            .categories
            .iter()
            .map(|category| &category.access)
            .chain(self.channels.iter().map(|channel| &channel.access));
        access.flat_map(Access::lists).all(|list| {
            let distinct: BTreeSet<_> = list.iter().collect();
            distinct.len() == list.len() && list.iter().all(|&role| role < self.roles.len())
        }) && self
            .channels
            .iter()
            .all(|channel| channel.category.is_none_or(|at| at < self.categories.len()))
    }

    pub fn member_permissions(&self) -> Permissions {
        self.member_permissions
    }

    /// Fills the server just inserted in this transaction. Starter names are
    /// stored in the creator's language. Answers the channel that gets the
    /// lines about who joined (GEL-138): the first text channel everyone sees
    /// and writes in.
    pub async fn build(
        &self,
        db: &mut PgConnection,
        server_id: Uuid,
        locale: Locale,
    ) -> Result<Option<Uuid>, ApiError> {
        let named = |starter: Option<Starter>, name: &str| {
            starter.map_or_else(
                || name.to_owned(),
                |starter| starter.name(locale).to_owned(),
            )
        };
        let mut role_ids = Vec::with_capacity(self.roles.len());
        for (position, role) in (0_i32..).zip(&self.roles) {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO server_roles \
                     (server_id, name, color, color2, icon, description, permissions, hoist, \
                      mentionable, self_assignable, position) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
            )
            .bind(server_id)
            .bind(&role.name)
            .bind(&role.color)
            .bind(&role.color2)
            .bind(&role.icon)
            .bind(&role.description)
            .bind(role.permissions.bits())
            .bind(role.hoist)
            .bind(role.mentionable)
            .bind(role.self_assignable)
            .bind(position)
            .fetch_one(&mut *db)
            .await?;
            role_ids.push(id);
        }

        // Categories and channels take the time of their server, `now()` in
        // its transaction, a microsecond apart: the clients tell by it that
        // nobody added them (GEL-115), and a v0.30 server orders by it
        // (remove the microseconds in v0.32).
        let mut categories = RoleRows::default();
        let mut category_ids = Vec::with_capacity(self.categories.len());
        for (place, category) in (0_i32..).zip(&self.categories) {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO categories \
                     (server_id, name, starter_key, limited, send_limited, position, \
                      created_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, now() + $6 * interval '1 microsecond') \
                 RETURNING id",
            )
            .bind(server_id)
            .bind(named(category.starter_key, &category.name))
            .bind(category.starter_key)
            .bind(category.access.seen_by.is_some())
            .bind(category.access.talk_by.is_some())
            .bind(place)
            .fetch_one(&mut *db)
            .await?;
            categories.add(id, &category.access, &role_ids);
            category_ids.push(id);
        }

        let mut channels = RoleRows::default();
        let mut greeting = None;
        for (place, channel) in (0_i32..).zip(&self.channels) {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO channels \
                     (server_id, category_id, name, starter_key, kind, user_limit, \
                      audio_quality, topic, content_warning, limited, send_limited, position, \
                      require_tag, created_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, \
                         now() + $12 * interval '1 microsecond') \
                 RETURNING id",
            )
            .bind(server_id)
            .bind(channel.category.map(|at| category_ids[at]))
            .bind(named(channel.starter_key, &channel.name))
            .bind(channel.starter_key)
            .bind(channel.kind.name())
            .bind(channel.user_limit)
            .bind(channel.audio_quality.name())
            .bind(&channel.topic)
            .bind(channel.content_warning)
            .bind(channel.access.seen_by.is_some())
            .bind(channel.access.talk_by.is_some())
            .bind(place)
            .bind(channel.require_tag)
            .fetch_one(&mut *db)
            .await?;
            for (place, tag) in (0_i32..).zip(&channel.tags) {
                sqlx::query(
                    "INSERT INTO forum_tags (forum_id, name, emoji, position) \
                     VALUES ($1, $2, $3, $4)",
                )
                .bind(id)
                .bind(&tag.name)
                .bind(&tag.emoji)
                .bind(place)
                .execute(&mut *db)
                .await?;
            }
            channels.add(id, &channel.access, &role_ids);
            if channel.kind == ChannelKind::Text && channel.access == Access::default() {
                greeting.get_or_insert(id);
            }
        }

        for (insert, rows) in [
            (
                "INSERT INTO category_roles (server_id, category_id, role_id) \
                 SELECT $1, * FROM unnest($2::uuid[], $3::uuid[])",
                categories.seen_by,
            ),
            (
                "INSERT INTO category_send_roles (server_id, category_id, role_id) \
                 SELECT $1, * FROM unnest($2::uuid[], $3::uuid[])",
                categories.talk_by,
            ),
            (
                "INSERT INTO channel_roles (server_id, channel_id, role_id) \
                 SELECT $1, * FROM unnest($2::uuid[], $3::uuid[])",
                channels.seen_by,
            ),
            (
                "INSERT INTO channel_send_roles (server_id, channel_id, role_id) \
                 SELECT $1, * FROM unnest($2::uuid[], $3::uuid[])",
                channels.talk_by,
            ),
        ] {
            if rows.is_empty() {
                continue;
            }
            let (places, roles): (Vec<Uuid>, Vec<Uuid>) = rows.into_iter().unzip();
            sqlx::query(insert)
                .bind(server_id)
                .bind(places)
                .bind(roles)
                .execute(&mut *db)
                .await?;
        }
        Ok(greeting)
    }
}

/// A forum's tags under the rules of [`tags`], each name once.
fn check_tags(list: &mut [Tag], errors: &mut FieldErrors) {
    let mut names = BTreeSet::new();
    if list.len() > tags::MAX {
        errors.insert("tags", "too_many");
    }
    for tag in list {
        if let Some(name) = tags::name(&tag.name, errors) {
            tag.name = name;
        }
        if let Some(emoji) = &tag.emoji {
            tag.emoji = validate::one_emoji("emoji", emoji, errors)
                .flatten()
                .map(str::to_owned);
        }
        if !names.insert(tag.name.to_lowercase()) {
            errors.insert("tags", "taken");
        }
    }
}

/// The (category or channel, role) rows of the two lists.
#[derive(Default)]
struct RoleRows {
    seen_by: Vec<(Uuid, Uuid)>,
    talk_by: Vec<(Uuid, Uuid)>,
}

impl RoleRows {
    fn add(&mut self, id: Uuid, access: &Access, role_ids: &[Uuid]) {
        for (rows, list) in [
            (&mut self.seen_by, &access.seen_by),
            (&mut self.talk_by, &access.talk_by),
        ] {
            rows.extend(list.iter().flatten().map(|&role| (id, role_ids[role])));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn stored() -> Value {
        json!({
            "version": 1,
            "member_permissions": ["view_channels", "send_messages"],
            "roles": [
                {
                    "name": "Leitung", "color": "blue", "color2": "teal", "icon": "👑",
                    "description": null, "permissions": ["manage_messages"], "hoist": true,
                    "mentionable": false, "self_assignable": false
                },
                {
                    "name": "Spiele", "color": "none", "color2": null, "icon": null,
                    "description": "Für Spieleabende", "permissions": [], "hoist": false,
                    "mentionable": true, "self_assignable": true
                }
            ],
            "categories": [
                { "name": "Textkanäle", "starter_key": "text_channels",
                  "seen_by": null, "talk_by": null }
            ],
            "channels": [
                { "name": "allgemein", "starter_key": "general", "kind": "text", "category": 0,
                  "user_limit": null, "audio_quality": "standard",
                  "seen_by": null, "talk_by": [0] },
                { "name": "Runde", "kind": "voice", "category": null, "user_limit": 5,
                  "audio_quality": "music", "topic": "Freitags\n**ab acht**",
                  "content_warning": "spoiler",
                  "seen_by": [0, 1], "talk_by": null },
                { "name": "hilfe", "kind": "forum", "category": 0, "user_limit": null,
                  "audio_quality": "standard", "topic": "Eine Frage je Beitrag",
                  "require_tag": true,
                  "tags": [{ "name": "Frage", "emoji": "❓" }, { "name": "Idee", "emoji": null }],
                  "seen_by": null, "talk_by": null }
            ]
        })
    }

    #[test]
    fn a_snapshot_survives_being_stored() {
        let layout = Layout::parse(stored()).unwrap();
        assert_eq!(serde_json::to_value(&layout).unwrap(), stored());
    }

    #[test]
    fn flags_this_server_does_not_know_are_dropped() {
        let mut snapshot = stored();
        snapshot["member_permissions"] = json!(["fly", "send_messages"]);
        snapshot["roles"][0]["permissions"] = json!(["manage_messages", "fly"]);
        let layout = Layout::parse(snapshot).unwrap();
        assert_eq!(
            layout.member_permissions,
            Permission::SendMessages.into(),
            "{layout:?}"
        );
        assert_eq!(
            layout.roles[0].permissions,
            Permission::ManageMessages.into()
        );
    }

    #[test]
    fn a_topic_names_no_id_and_stays_within_its_limit() {
        let id = Uuid::from_u128;
        let names = HashMap::from([
            (id(1), "#plan".to_owned()),
            (id(2), "@Leitung".to_owned()),
            (id(3), format!("#{}", "x".repeat(100))),
        ]);
        let topic = format!(
            "<#{}> <@&{}> <@{}> <:hobel:{}> <#{}> <t:0>",
            id(1),
            id(2),
            id(8),
            id(9),
            id(7)
        );
        assert_eq!(
            topic_without_ids(&topic, &names),
            "#plan @Leitung @… :hobel: #… <t:0>"
        );
        let long = format!("<#{}>", id(3)).repeat(20);
        let cut = topic_without_ids(&long, &names);
        assert_eq!(cut.chars().count(), validate::TOPIC_MAX);
    }

    #[test]
    fn a_snapshot_that_breaks_a_rule_is_refused() {
        let role = |n: usize| {
            let mut role = stored()["roles"][1].clone();
            role["name"] = json!(format!("Rolle {n}"));
            role
        };
        let channel = |n: usize| {
            let mut channel = stored()["channels"][1].clone();
            channel["name"] = json!(format!("Runde {n}"));
            channel
        };
        for (at, value) in [
            ("/version", json!(2)),
            ("/member_permissions", json!(["administrator"])),
            ("/roles", (0..51).map(role).collect()),
            ("/roles/0/name", json!("Inhaber")),
            ("/roles/0/name", json!("SPIELE")),
            ("/roles/0/color", json!("mauve")),
            ("/roles/0/color2", json!("blue")),
            ("/roles/0/icon", json!("nope")),
            ("/roles/1/description", json!("x".repeat(101))),
            ("/roles/1/permissions", json!(["manage_messages"])),
            ("/categories/0/name", json!(" ")),
            ("/categories/0/starter_key", json!("general")),
            ("/categories/0/seen_by", json!([2])),
            ("/channels", (0..500).map(channel).collect()),
            ("/channels/0/name", json!("x".repeat(101))),
            ("/channels/0/kind", json!("dm")),
            ("/channels/0/kind", json!("voice")),
            ("/channels/0/kind", json!("post")),
            ("/channels/2/kind", json!("text")),
            ("/channels/2/tags/0/name", json!("IDEE")),
            ("/channels/2/tags/0/emoji", json!("nope")),
            (
                "/channels/2/tags",
                (0..21)
                    .map(|n| json!({ "name": format!("Tag {n}"), "emoji": null }))
                    .collect(),
            ),
            ("/channels/0/category", json!(1)),
            ("/channels/0/user_limit", json!(5)),
            ("/channels/0/audio_quality", json!("music")),
            ("/channels/0/talk_by", json!([0, 0])),
            ("/channels/1/user_limit", json!(100)),
            ("/channels/1/topic", json!("x".repeat(1025))),
            ("/channels/1/audio_quality", json!("lossless")),
            ("/channels/1/content_warning", json!("gore")),
        ] {
            let mut snapshot = stored();
            *snapshot.pointer_mut(at).unwrap() = value.clone();
            assert_eq!(Layout::parse(snapshot), None, "{at}: {value}");
        }
    }
}
