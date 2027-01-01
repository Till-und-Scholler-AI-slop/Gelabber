//! `/api/servers/*`: servers, their members, categories, channels and invite
//! links (issue #4). Every route needs a session; every read goes through
//! the caller's membership, so a foreign server id is a `404`.
//!
//! Permission model, on purpose coarse: the owner may do everything; every
//! other member holds the base role "Alle Mitglieder" (`member_permissions`)
//! plus their custom roles (`roles`, v0.10), and their flags are the union.
//! Kick/ban need `moderate_members`; deleting someone else's message needs
//! `manage_messages`. No general per-channel overwrites: a channel only has
//! two role lists, who sees it and who writes or speaks in it (GEL-92).

pub mod access;
pub mod afk;
pub mod audit;
pub mod ban_deletion;
pub mod bots;
pub mod channel;
pub mod content_warning;
pub mod emoji;
pub mod events;
pub mod export;
pub mod first_members;
pub mod flags;
pub mod image;
pub mod invite;
pub mod joins;
pub mod layout;
pub mod live_preview;
pub mod member_profile;
pub mod membership;
pub mod moderation;
pub mod permissions;
pub mod position;
pub mod rail;
pub mod ring;
pub mod roles;
pub mod rules;
pub mod safety;
pub mod stats;
pub mod template;
pub mod validate;
pub mod voice_moderation;
pub mod webhooks;
pub mod welcome;
pub mod whiteboard;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::{self, CurrentUser, EndReason};
use crate::auth::user::ProfileSummary;
use crate::directory;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::{EventKind, Recheck, delivery, publish_server};
use crate::i18n::layouts::StarterLayout;
use crate::json::Body;
use crate::messages::{self, validate::CONTENT_MAX};
use crate::notifications;
use crate::operator::measure::Measure;
use crate::path::Id;
use crate::state::AppState;

use self::audit::{Action, Changes, Entry};
use self::channel::{Category, Channel, ChannelKind};
use self::image::ServerImage;
use self::joins::JoinedVia;
use self::membership::{Membership, Role};
use self::permissions::{Permission, Permissions};
use self::rules::Rules;
use self::stats::Tally;
use self::welcome::Welcome;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers", get(list_servers).post(create_server))
        .route(
            "/api/servers/{id}",
            get(get_server).patch(update_server).delete(delete_server),
        )
        .route("/api/servers/{id}/leave", post(leave_server))
        .route("/api/servers/{id}/transfer", post(transfer_server))
        .merge(audit::router())
        .merge(bots::router())
        .merge(channel::router())
        .merge(content_warning::router())
        .merge(emoji::router())
        .merge(events::router())
        .merge(first_members::router())
        .merge(flags::router())
        .merge(image::router())
        .merge(invite::router())
        .merge(joins::router())
        .merge(live_preview::router())
        .merge(member_profile::router())
        .merge(moderation::router())
        .merge(position::router())
        .merge(rail::router())
        .merge(ring::router())
        .merge(roles::router())
        .merge(rules::router())
        .merge(safety::router())
        .merge(stats::router())
        .merge(template::router())
        .merge(voice_moderation::router())
        .merge(webhooks::router())
        .merge(whiteboard::router())
}

/// The select list that builds a [`ServerRow`] from `servers s`. Every query
/// that returns one uses it (`INSERT … AS s` / `UPDATE … AS s` included).
macro_rules! server_columns {
    () => {
        "s.id, s.name, s.owner_id, s.member_permissions, s.icon_url, s.banner_url, \
         s.description, s.created_at, s.default_notify_level, s.afk_channel_id, s.afk_timeout_s, s.system_channel_id, \
         s.join_approval, s.join_request_prompt, s.join_message_required, s.stats_since, s.adult, s.accent"
    };
}
pub(crate) use server_columns;

/// The `servers` row as stored.
#[derive(Debug, Clone, FromRow, PartialEq, Eq)]
pub struct ServerRow {
    pub id: Uuid,
    pub name: String,
    pub owner_id: Uuid,
    #[sqlx(try_from = "i32")]
    pub member_permissions: Permissions,
    /// Uploaded icon (`/api/server-icons/{server}/{file}`), see `image`.
    pub icon_url: Option<String>,
    /// Uploaded banner (`/api/server-banners/{server}/{file}`), likewise.
    pub banner_url: Option<String>,
    /// One line about the server (GEL-130), `""` without one. The directory
    /// shows it too, so a listed server has one.
    pub description: String,
    pub created_at: DateTime<Utc>,
    pub default_notify_level: DefaultLevel,
    /// The voice channel idle members are moved to, where nobody speaks
    /// (GEL-198, [`afk`]); `None`: nobody is moved.
    pub afk_channel_id: Option<Uuid>,
    /// After how many seconds without input or speech: one of
    /// [`validate::AFK_TIMEOUTS`].
    pub afk_timeout_s: i32,
    /// The text channel that gets a line when someone joins (GEL-138,
    /// [`joins`]); `None`: no lines.
    pub system_channel_id: Option<Uuid>,
    /// Whoever joins asks first (GEL-153), except through a link of someone
    /// who may let people in ([`invite`]).
    pub join_approval: bool,
    /// What the server asks who wants to join, and whether they have to
    /// write something (GEL-150).
    pub join_request_prompt: Option<String>,
    pub join_message_required: bool,
    /// Since when its statistics count (GEL-288, [`stats`]).
    pub stats_since: DateTime<Utc>,
    /// Marked "18+" (GEL-264, [`content_warning`]). Such a server is never in
    /// the directory.
    pub adult: bool,
    /// The accent colour it suggests to its members (GEL-232), `#rrggbb` in
    /// lower case.
    pub accent: Option<String>,
}

/// The notification level of a member without a setting of their own for
/// the server (GEL-203), as its owner chose it. Push, the unread rows and so
/// the pages' badges and notices read it as the end of one chain: the
/// channel's setting, else the server's, else this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum DefaultLevel {
    All,
    Mentions,
}

/// A server as one particular member sees it: the row plus *their* role and
/// effective flags. This is what the sidebar lists.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ServerView {
    pub id: Uuid,
    pub name: String,
    pub owner_id: Uuid,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    pub description: String,
    pub created_at: DateTime<Utc>,
    pub default_notify_level: DefaultLevel,
    /// The AFK channel (GEL-198), to members who cannot see it too, and the
    /// seconds after which idle members are moved there.
    pub afk_channel_id: Option<Uuid>,
    pub afk_timeout_s: i32,
    /// Where a line says who joined (GEL-138), likewise.
    pub system_channel_id: Option<Uuid>,
    /// New members need approval (GEL-153), and what a request to join is
    /// asked (GEL-150).
    pub join_approval: bool,
    pub join_request_prompt: Option<String>,
    pub join_message_required: bool,
    /// The whole server is marked "18+" (GEL-264), and whether the caller
    /// still has to confirm its notice.
    pub adult: bool,
    pub adult_notice: bool,
    /// The accent colour clients show in the server in place of that of the
    /// caller's theme (GEL-232), unless the caller switched it off
    /// ([`crate::themes`]).
    pub accent: Option<String>,
    pub role: Role,
    /// The caller's effective flags, as their roles grant them: a timeout
    /// leaves them as they are.
    pub permissions: Permissions,
    /// The mask every non-owner member holds (editable by `manage_server`).
    pub member_permissions: Permissions,
    /// An operator blocked the server: it stays in the list so the client
    /// can explain, and everything but leaving and deleting answers
    /// `403 server_blocked`.
    pub blocked: bool,
    /// When the caller's timeout ends (GEL-113); `None` without one.
    pub timeout_until: Option<DateTime<Utc>>,
    /// The operator's reason, end date and contact while `blocked`
    /// (GEL-176). Only the server list carries a blocked server, so every
    /// other answer has `null`.
    pub block: Option<Measure>,
    /// When the caller's waiting period as a new member ends (GEL-157);
    /// `None` while they do not wait.
    pub waiting_until: Option<DateTime<Utc>>,
    /// The caller joined while the server had roles to pick and has not
    /// closed the step that offers them (GEL-163, [`roles`]).
    pub role_choice: bool,
    /// The caller has to accept the server's rules before they write, react
    /// or join voice (GEL-160, [`rules`]).
    pub needs_rules: bool,
    /// The server's active pause of joins (GEL-157), for callers holding
    /// `manage_server` or `moderate_members`; `None` for everyone else.
    pub joins_pause: Option<safety::JoinsPause>,
    /// Since when the server's statistics count (GEL-288, [`stats`]).
    pub stats_since: DateTime<Utc>,
    /// The folder the caller put the server in on their rail (GEL-192,
    /// [`rail`]). The list is in the caller's order (GEL-189), a folder's
    /// servers one after another.
    pub rail_folder: Option<rail::RailFolder>,
    /// Always true: every server has a whiteboard (GEL-284), but a v0.33 web
    /// client refuses a server without this. remove in v0.35.
    pub whiteboard: bool,
    /// Always true: every server has webhooks (GEL-337), but a v0.33 web
    /// client refuses a server without this. remove in v0.35.
    pub webhooks: bool,
}

impl From<Membership> for ServerView {
    fn from(m: Membership) -> Self {
        let role = m.role();
        let permissions = m.permissions();
        let blocked = m.blocked;
        let joins_pause = m.joins_pause().filter(|_| safety::exempt(&m));
        Self {
            id: m.server.id,
            name: m.server.name,
            owner_id: m.server.owner_id,
            icon_url: m.server.icon_url,
            banner_url: m.server.banner_url,
            description: m.server.description,
            created_at: m.server.created_at,
            default_notify_level: m.server.default_notify_level,
            afk_channel_id: m.server.afk_channel_id,
            afk_timeout_s: m.server.afk_timeout_s,
            system_channel_id: m.server.system_channel_id,
            join_approval: m.server.join_approval,
            join_request_prompt: m.server.join_request_prompt,
            join_message_required: m.server.join_message_required,
            adult: m.server.adult,
            adult_notice: m.adult_notice,
            accent: m.server.accent,
            role,
            permissions,
            member_permissions: m.server.member_permissions,
            blocked,
            timeout_until: m.timeout_until,
            block: None,
            waiting_until: m.waiting_until,
            role_choice: m.role_choice,
            needs_rules: m.needs_rules,
            joins_pause,
            stats_since: m.server.stats_since,
            rail_folder: m.rail_folder.map(|sqlx::types::Json(folder)| folder),
            whiteboard: true,
            webhooks: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct MemberRow {
    /// The names, the picture and the parts of the profile card the member
    /// list shows; the rest comes from `GET /api/users/{id}` when a card
    /// opens.
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub profile: ProfileSummary,
    /// The name and the picture the member chose for this server (GEL-91,
    /// GEL-94).
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub shown: member_profile::Shown,
    pub joined_at: DateTime<Utc>,
    /// The member's custom roles, by position.
    pub role_ids: Vec<Uuid>,
    /// When the member's timeout ends (GEL-113). Only moderators and the
    /// member themselves get it; `None` for everyone else.
    pub timeout_until: Option<DateTime<Utc>>,
    /// Its owner deactivated the account (GEL-287): the list labels it.
    pub deactivated: bool,
    /// A bot (GEL-292): the list labels it.
    pub bot: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Member {
    #[serde(flatten)]
    pub user: MemberRow,
    pub role: Role,
}

/// `GET /api/servers/{id}`: everything the client needs after a server
/// switch, in one round trip.
#[derive(Debug, Clone, Serialize)]
pub struct ServerDetail {
    #[serde(flatten)]
    pub server: ServerView,
    pub categories: Vec<Category>,
    pub channels: Vec<Channel>,
    pub members: Vec<Member>,
    /// The server's custom roles, by position. Every member sees them.
    pub roles: Vec<roles::Role>,
    /// The server's own emoji (GEL-349), by name.
    pub emoji: Vec<emoji::Emoji>,
    /// The text at the top of the overview (GEL-156).
    pub welcome: Option<Welcome>,
    /// How strangers get in through the directory, so that every member sees
    /// that they can (GEL-168); `None` while the directory does not show the
    /// server.
    pub directory_join_mode: Option<directory::validate::JoinMode>,
    /// The server's rules (GEL-160).
    pub rules: Option<Rules>,
    /// Those of `channels` whose content warning the caller still has to
    /// confirm (GEL-264).
    pub channel_notices: Vec<Uuid>,
    /// `members` holds only the people of the channel asked for
    /// ([`first_members`]): the client reads the detail again without
    /// `people_of` for all of them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub members_left_out: bool,
    /// Always true: every server has forums (GEL-272), but a v0.33 web
    /// client refuses a server detail without this. remove in v0.35.
    pub forums: bool,
}

/// What `PATCH /api/servers/{id}` answers: the server with the settings that
/// only its detail carries.
#[derive(Debug, Serialize)]
struct UpdatedServer {
    #[serde(flatten)]
    server: ServerView,
    welcome: Option<Welcome>,
    rules: Option<Rules>,
}

#[derive(Debug, Deserialize)]
pub struct CreateServerBody {
    #[serde(default)]
    pub name: String,
    /// What the server starts with (GEL-142): the id of a starter layout or
    /// the code of a template link. Omit for the empty one.
    pub template: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TransferBody {
    #[serde(default)]
    pub user_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateServerBody {
    pub name: Option<String>,
    /// Empty for none, which a server in the directory cannot have.
    pub description: Option<String>,
    /// Full replacement of the member flag set, as names.
    pub member_permissions: Option<Vec<String>>,
    /// `all` or `mentions`: see [`DefaultLevel`].
    pub default_notify_level: Option<String>,
    /// A voice channel of the server, or empty for none.
    pub afk_channel_id: Option<String>,
    pub afk_timeout_s: Option<i32>,
    /// A text channel of the server, or empty for none.
    pub system_channel_id: Option<String>,
    /// The text at the top of the overview (GEL-156), or empty for none.
    pub welcome_text: Option<String>,
    /// The owner's alone, as are the next two: see [`ServerRow`].
    pub join_approval: Option<bool>,
    /// Empty for none.
    pub join_request_prompt: Option<String>,
    pub join_message_required: Option<bool>,
    /// The server's rules (GEL-160), or empty for none.
    pub rules_text: Option<String>,
    /// Whether members must accept the rules. Omitted, new rules are to be
    /// accepted.
    pub rules_required: Option<bool>,
    /// Marks the server "18+" (GEL-264), which takes it out of the directory.
    pub adult: Option<bool>,
    /// `#rrggbb`, or empty for none (GEL-232).
    pub accent: Option<String>,
}

/// A membership of the server list, with the block's reason and end.
#[derive(Debug, FromRow)]
struct ListedRow {
    #[sqlx(flatten)]
    membership: Membership,
    blocked_reason: Option<String>,
    blocked_until: Option<DateTime<Utc>>,
}

async fn list_servers(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<ServerView>>, ApiError> {
    let rows = sqlx::query_as::<_, ListedRow>(concat!(
        "SELECT ",
        membership::membership_columns!(),
        ", s.blocked_reason, s.blocked_until \
         FROM server_members m JOIN servers s ON s.id = m.server_id \
         WHERE m.user_id = $1 ORDER BY ",
        rail::rail_order!()
    ))
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let contact = state.operator_contact.as_ref();
    let views = rows
        .into_iter()
        .map(|row| {
            let blocked = row.membership.blocked;
            let mut view = ServerView::from(row.membership);
            view.block =
                blocked.then(|| Measure::new(row.blocked_reason, row.blocked_until, contact));
            view
        })
        .collect();
    Ok(Json(views))
}

/// Creates the server with its owner membership and what the chosen
/// template holds (GEL-142), all of it or nothing. Without one that is a
/// first text channel (`#allgemein` under "Textkanäle") and a voice room
/// ("Wohnzimmer" under "Sprachkanäle"), so it is usable the moment it
/// exists. Who joins later gets a line in the first open text channel
/// (GEL-138).
/// Answers with the full detail so the client can render it without a
/// second request.
async fn create_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<CreateServerBody>,
) -> Result<Response, ApiError> {
    let mut errors = FieldErrors::new();
    let name = validate::name(&body.name, &mut errors);
    validate::finish(errors)?;
    let name = name.expect("validated");
    let layout = match &body.template {
        Some(template) => template::layout(&state, &user, template).await?,
        None => StarterLayout::Empty.layout(user.locale),
    };

    let mut tx = state.db.begin().await?;
    // Waits for an account deletion that holds the row and then refuses: a
    // deleted account must not end up owning a server (`account::delete_me`).
    if !account_alive(&mut tx, user.id).await? {
        return Err(ApiError::Unauthenticated);
    }
    let mut server = sqlx::query_as::<_, ServerRow>(concat!(
        "INSERT INTO servers AS s (name, owner_id, member_permissions) VALUES ($1, $2, $3) \
         RETURNING ",
        server_columns!()
    ))
    .bind(&name)
    .bind(user.id)
    .bind(layout.member_permissions().bits())
    .fetch_one(&mut *tx)
    .await?;
    // Before the roles exist: the owner is offered none to pick.
    joins::insert_member(&mut tx, server.id, user.id, &JoinedVia::Created).await?;
    server.system_channel_id = layout.build(&mut tx, server.id, user.locale).await?;
    sqlx::query("UPDATE servers SET system_channel_id = $2 WHERE id = $1")
        .bind(server.id)
        .bind(server.system_channel_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    info!(server_id = %server.id, owner_id = %user.id, "server created");
    // The creator is shown on it at once if connected (GEL-164). No lock:
    // the creator is the only member and the owner cannot leave.
    if let Err(err) = state.gateway.announce_member(user.id, server.id).await {
        warn!(error = err.code(), server_id = %server.id, "creator's presence not announced");
    }

    let detail = load_detail(&state, Membership::base(server, user.id), None).await?;
    Ok((StatusCode::CREATED, Json(detail)).into_response())
}

#[derive(Deserialize)]
struct DetailParams {
    /// The channel the client opens the server at, where it can show it
    /// before a long member list is there ([`first_members`]).
    people_of: Option<Uuid>,
}

async fn get_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<DetailParams>,
) -> Result<Json<ServerDetail>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    let only = match params.people_of {
        Some(channel_id) => first_members::load(&state, &member, channel_id).await?,
        None => None,
    };
    Ok(Json(load_detail(&state, member, only).await?))
}

/// `only`: the members to list, or `None` for all of them.
async fn load_detail(
    state: &AppState,
    member: Membership,
    only: Option<Vec<Uuid>>,
) -> Result<ServerDetail, ApiError> {
    let db = &state.db;
    let server_id = member.server.id;
    let listed = only.as_deref().map_or(Listed::All, Listed::Ids);
    let (
        categories,
        channels,
        members,
        roles,
        emoji,
        welcome,
        directory_join_mode,
        rules,
        mut channel_notices,
    ) = tokio::try_join!(
        channel::list_categories(db, server_id),
        channel::list_channels(db, server_id),
        list_members(state, server_id, member.user_id, listed),
        roles::list(db, server_id),
        emoji::list(db, server_id),
        welcome::load(db, server_id),
        directory::shown_join_mode(state, server_id),
        rules::load(db, server_id),
        content_warning::unconfirmed_channels(db, server_id, member.user_id),
    )?;
    let (categories, channels) = visible_to(&member, categories, channels);
    channel_notices.retain(|id| channels.iter().any(|channel| channel.id == *id));
    let members = members_seen_by(&member, members);
    Ok(ServerDetail {
        members_left_out: only.is_some(),
        forums: true,
        server: member.into(),
        categories,
        channels,
        members,
        roles,
        emoji,
        welcome,
        directory_join_mode,
        rules,
        channel_notices,
    })
}

/// The rows as `caller` may read them.
fn members_seen_by(caller: &Membership, rows: Vec<ListedMember>) -> Vec<Member> {
    let moderates = caller.can(Permission::ModerateMembers);
    rows.into_iter()
        .map(
            |ListedMember {
                 row: mut user,
                 card_whole,
             }| {
                let id = user.profile.user_id;
                if !moderates && id != caller.user_id {
                    user.timeout_until = None;
                }
                if !card_whole {
                    user.profile = user.profile.reduced();
                }
                Member {
                    role: if id == caller.server.owner_id {
                        Role::Owner
                    } else {
                        Role::Member
                    },
                    user,
                }
            },
        )
        .collect()
}

/// What of the server's layout the caller sees: the channels [`Membership::sees`]
/// allows, and the categories that hold one of them or, holding no hidden
/// channel, that [`Membership::sees_category`] allows (GEL-95). Empty open
/// categories stay, so `manage_channels` holders can fill them.
fn visible_to(
    member: &Membership,
    categories: Vec<Category>,
    channels: Vec<Channel>,
) -> (Vec<Category>, Vec<Channel>) {
    let (channels, hidden): (Vec<Channel>, Vec<Channel>) = channels
        .into_iter()
        .partition(|channel| member.sees(channel));
    let categories = categories
        .into_iter()
        .filter(|category| {
            let holds = |list: &[Channel]| {
                list.iter()
                    .any(|channel| channel.category_id == Some(category.id))
            };
            holds(&channels) || (!holds(&hidden) && member.sees_category(category))
        })
        .collect();
    (categories, channels)
}

/// SQL: the [`MemberRow`]s of server `$1`, with `$2` as
/// `AppState::directory`.
macro_rules! member_rows {
    () => {
        member_rows!("")
    };
    ($($more:expr),+) => {
        concat!(
            "SELECT m.user_id, u.name, u.username, u.avatar_url, m.nickname, \
                 m.avatar_url AS server_avatar_url, m.joined_at, ",
            $crate::status_columns!(),
            ", u.accent_color, \
             u.avatar_decoration, u.name_font, u.name_color, \
             ARRAY(SELECT mr.role_id FROM server_member_roles mr \
                     JOIN server_roles r ON r.id = mr.role_id \
                    WHERE mr.server_id = m.server_id AND mr.user_id = m.user_id \
                    ORDER BY r.position, r.id) AS role_ids, \
             (SELECT t.until FROM server_timeouts t \
               WHERE t.server_id = m.server_id AND t.user_id = m.user_id \
                 AND t.until > now()) AS timeout_until, \
             u.deactivated_at IS NOT NULL AS deactivated, u.kind = 'bot' AS bot, ",
            $crate::worn_tag!("$2"),
            " AS tag",
            $($more,)+
            " FROM server_members m JOIN users u ON u.id = m.user_id \
         WHERE m.server_id = $1"
        )
    };
}

#[derive(FromRow)]
struct ListedMember {
    #[sqlx(flatten)]
    row: MemberRow,
    card_whole: bool,
}

/// Which members [`list_members`] lists.
#[derive(Clone, Copy)]
enum Listed<'a> {
    All,
    Ids(&'a [Uuid]),
    /// Those whose name one of the texts starts with.
    Named(&'a [String]),
}

async fn list_members(
    state: &AppState,
    server_id: Uuid,
    viewer: Uuid,
    listed: Listed<'_>,
) -> Result<Vec<ListedMember>, ApiError> {
    macro_rules! listed {
        ($which:literal) => {
            concat!(
                member_rows!(", ", crate::card_whole!("$3"), " AS card_whole"),
                $which,
                " ORDER BY m.joined_at, m.user_id"
            )
        };
    }
    let sql = match listed {
        Listed::All => listed!(""),
        Listed::Ids(_) => listed!(" AND m.user_id = ANY($4)"),
        Listed::Named(_) => listed!(
            " AND u.name <> '' \
              AND EXISTS (SELECT 1 FROM unnest($4::text[]) t (text) WHERE starts_with(t.text, u.name))"
        ),
    };
    let query = sqlx::query_as::<_, ListedMember>(sql)
        .bind(server_id)
        .bind(state.directory)
        .bind(viewer);
    let query = match listed {
        Listed::All => query,
        Listed::Ids(ids) => query.bind(ids),
        Listed::Named(texts) => query.bind(texts),
    };
    Ok(query.fetch_all(&state.db).await?)
}

/// After the commit of a join (invite, open listing, accepted request):
/// the server's members see the new member in their lists at once (#621).
/// A server event `{"t": "c", "i": <user>, "d": {"k": "j", "member": …}}`
/// carrying the row `GET /api/servers/{id}` lists. Best effort, like the
/// other server events: a client that misses it has the member on its next
/// detail read. Nothing when they already left again. Someone who answers
/// the requests to join from now on hears how many wait.
///
/// Read and published under the server row, shared (GEL-68). A leave, kick
/// or ban holds the row exclusively while it removes the member and
/// publishes its own event, so it either waits for this event or has
/// removed the member before the read here: "j" never follows that "l".
pub(crate) async fn publish_joined(state: &AppState, server_id: Uuid, user_id: Uuid) {
    // The line about it (`joins::insert_member`).
    delivery::wake(state);
    let mut tx = match membership::lock_server(&state.db, server_id, false).await {
        Ok(tx) => tx,
        // Deleted meanwhile; its members are gone with it.
        Err(ApiError::NotFound) => return,
        Err(err) => {
            warn!(error = err.code(), %server_id, "server not locked for the join event");
            return;
        }
    };
    let row = sqlx::query_as::<_, MemberRow>(concat!(member_rows!(), " AND m.user_id = $3"))
        .bind(server_id)
        .bind(state.directory)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(err) => {
            warn!(error = %err, %server_id, "joined member not loaded for the event");
            return;
        }
    };
    // Joining never makes the owner: the owner created the server. Every
    // member gets the event, so it names no timeout a rejoin kept; the
    // moderators' next detail read does.
    let member = Member {
        user: MemberRow {
            timeout_until: None,
            ..row
        },
        role: Role::Member,
    };
    if let Err(err) = publish_server(
        state,
        server_id,
        EventKind::C,
        Some(user_id),
        Some(serde_json::json!({ "k": "j", "member": member })),
    )
    .await
    {
        warn!(error = err.code(), %server_id, "member joined event not published");
    }
    // Shown at once if connected (GEL-164); still under the shared server
    // row, so a leave or kick either waits for it or comes before the read.
    if let Err(err) = state.gateway.announce_member(user_id, server_id).await {
        warn!(error = err.code(), %server_id, "joined member's presence not announced");
    }
    // Releases the row; nothing was written.
    if let Err(err) = tx.commit().await {
        warn!(error = %err, %server_id, "join event lock not released cleanly");
    }
    crate::directory::requests::tell_joined(state, server_id, user_id).await;
}

/// Whether `channel_id` is a channel of `kind` in the server that `member`
/// sees, so that they can choose it in its settings.
async fn sees_channel(
    db: &mut sqlx::PgConnection,
    member: &Membership,
    channel_id: Uuid,
    kind: ChannelKind,
) -> Result<bool, ApiError> {
    Ok(
        voice_moderation::channels(db, member.server.id, &[channel_id])
            .await?
            .iter()
            .any(|channel| channel.kind == kind && member.sees(channel)),
    )
}

async fn update_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<UpdateServerBody>,
) -> Result<Json<UpdatedServer>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageServer)?;
    if body.join_approval.is_some()
        || body.join_request_prompt.is_some()
        || body.join_message_required.is_some()
    {
        member.require_owner()?;
    }

    let mut errors = FieldErrors::new();
    let name = body.name.and_then(|raw| validate::name(&raw, &mut errors));
    let description = body
        .description
        .and_then(|raw| validate::description(&raw, &mut errors));
    if state.directory
        && description.as_deref() == Some("")
        && directory::is_listed(&mut tx, server_id).await?
    {
        errors.insert("description", "required");
    }
    let member_permissions = body
        .member_permissions
        .and_then(|names| validate::permissions(&names, "member_permissions", &mut errors));
    if member_permissions.is_some_and(|flags| flags.contains(Permission::Administrator)) {
        // Only custom roles carry it (GEL-319): everyone would be one.
        errors.insert("member_permissions", "invalid");
    }
    let default_notify_level = body.default_notify_level.and_then(|raw| {
        let level = serde_json::from_value::<DefaultLevel>(serde_json::Value::String(raw));
        if level.is_err() {
            errors.insert("default_notify_level", "invalid");
        }
        level.ok()
    });
    let afk_channel = validate::optional_id(
        body.afk_channel_id.as_deref(),
        "afk_channel_id",
        &mut errors,
    );
    if let Some(Some(id)) = afk_channel
        && !sees_channel(&mut tx, &member, id, ChannelKind::Voice).await?
    {
        errors.insert("afk_channel_id", "invalid");
    }
    let afk_timeout = validate::afk_timeout(body.afk_timeout_s, &mut errors);
    let system_channel = validate::optional_id(
        body.system_channel_id.as_deref(),
        "system_channel_id",
        &mut errors,
    );
    if let Some(Some(id)) = system_channel
        && !sees_channel(&mut tx, &member, id, ChannelKind::Text).await?
    {
        errors.insert("system_channel_id", "invalid");
    }
    let welcome_text = body
        .welcome_text
        .and_then(|raw| messages::validate::text("welcome_text", &raw, CONTENT_MAX, &mut errors));
    let join_prompt = body.join_request_prompt.as_deref().and_then(|raw| {
        directory::validate::request_prompt("join_request_prompt", raw, &mut errors)
    });
    let rules_text = body
        .rules_text
        .and_then(|raw| messages::validate::text("rules_text", &raw, rules::TEXT_MAX, &mut errors));
    let accent = body
        .accent
        .and_then(|raw| validate::accent(&raw, &mut errors));
    let rules_before = rules::load(&mut *tx, server_id).await?;
    if body.rules_required == Some(true) && rules_text.is_none() && rules_before.is_none() {
        errors.insert("rules_required", "invalid");
    }
    validate::finish(errors)?;
    if let Some(flags) = member_permissions {
        // Only a flag switched on is a grant (GEL-317).
        member.require_held(flags.minus(member.server.member_permissions))?;
    }
    if name.is_none()
        && description.is_none()
        && member_permissions.is_none()
        && default_notify_level.is_none()
        && afk_channel.is_none()
        && afk_timeout.is_none()
        && system_channel.is_none()
        && welcome_text.is_none()
        && body.join_approval.is_none()
        && join_prompt.is_none()
        && body.join_message_required.is_none()
        && rules_text.is_none()
        && body.rules_required.is_none()
        && body.adult.is_none()
        && accent.is_none()
    {
        return Ok(Json(UpdatedServer {
            server: member.into(),
            welcome: welcome::load(&mut *tx, server_id).await?,
            rules: rules_before,
        }));
    }

    // Only the base role's flags change access; a rename alone does not.
    let before = match member_permissions {
        Some(_) => Some(access::snapshot(&state, &mut tx, server_id).await?),
        None => None,
    };
    let server = sqlx::query_as::<_, ServerRow>(concat!(
        "UPDATE servers AS s \
         SET name = COALESCE($2, s.name), \
             member_permissions = COALESCE($3, s.member_permissions), \
             default_notify_level = COALESCE($4, s.default_notify_level), \
             afk_channel_id = CASE WHEN $5 THEN $6 ELSE s.afk_channel_id END, \
             afk_timeout_s = COALESCE($7, s.afk_timeout_s), \
             system_channel_id = CASE WHEN $8 THEN $9 ELSE s.system_channel_id END, \
             description = COALESCE($10, s.description), \
             join_approval = COALESCE($11, s.join_approval), \
             join_request_prompt = CASE WHEN $12 THEN $13 ELSE s.join_request_prompt END, \
             join_message_required = COALESCE($14, s.join_message_required), \
             adult = COALESCE($15, s.adult), \
             accent = CASE WHEN $16 THEN $17 ELSE s.accent END, \
             updated_at = now() \
         WHERE s.id = $1 \
         RETURNING ",
        server_columns!()
    ))
    .bind(server_id)
    .bind(name.as_deref())
    .bind(member_permissions.map(Permissions::bits))
    .bind(default_notify_level)
    .bind(afk_channel.is_some())
    .bind(afk_channel.flatten())
    .bind(afk_timeout)
    .bind(system_channel.is_some())
    .bind(system_channel.flatten())
    .bind(description)
    .bind(body.join_approval)
    .bind(join_prompt.is_some())
    .bind(join_prompt.flatten())
    .bind(body.join_message_required)
    .bind(body.adult)
    .bind(accent.is_some())
    .bind(accent.flatten())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if let Some(flags) = member_permissions {
        info!(server_id = %server_id, member_permissions = %flags, "member permissions changed");
    }
    if let Some(before) = &before {
        membership::require_still_manages(&mut tx, server_id, user.id).await?;
        access::after_change(&state, &mut tx, server_id, before).await?;
    }
    let afk_moved = server.afk_channel_id != member.server.afk_channel_id;
    if afk_moved && let Some(channel) = server.afk_channel_id {
        // Nobody speaks there from now on, the owner included: every media
        // connection in it ends, and the next ticket has no microphone.
        crate::media::revoke_channel(&state.redis, channel).await?;
    }
    let unlisted = server.adult && directory::unlist(&mut tx, server_id).await?;
    let welcome_changed = match &welcome_text {
        Some(text) => welcome::store(&mut tx, server_id, text).await?,
        None => false,
    };
    let (text, required) = rules::edited(rules_before.as_ref(), rules_text, body.rules_required);
    rules::store(&mut tx, server_id, text.as_deref(), required).await?;
    let changes = Changes::default()
        .field("name", &member.server.name, &server.name)
        .field(
            "description",
            &member.server.description,
            &server.description,
        )
        .field(
            "permissions",
            member.server.member_permissions,
            server.member_permissions,
        )
        .field(
            "default_notify_level",
            member.server.default_notify_level,
            server.default_notify_level,
        )
        .field(
            "afk_channel",
            channel::channel_name(&mut tx, member.server.afk_channel_id).await?,
            channel::channel_name(&mut tx, server.afk_channel_id).await?,
        )
        .field(
            "afk_timeout_s",
            member.server.afk_timeout_s,
            server.afk_timeout_s,
        )
        .field(
            "system_channel",
            channel::channel_name(&mut tx, member.server.system_channel_id).await?,
            channel::channel_name(&mut tx, server.system_channel_id).await?,
        )
        .field(
            "join_approval",
            member.server.join_approval,
            server.join_approval,
        )
        .field(
            "request_prompt",
            &member.server.join_request_prompt,
            &server.join_request_prompt,
        )
        .field(
            "message_required",
            member.server.join_message_required,
            server.join_message_required,
        )
        .unnamed("welcome_text", welcome_changed)
        .unnamed(
            "rules_text",
            text != rules_before.as_ref().map(|rules| rules.text.clone()),
        )
        .field(
            "rules_required",
            rules_before.is_some_and(|rules| rules.required),
            required,
        )
        .field("adult", member.server.adult, server.adult)
        .field("accent", &member.server.accent, &server.accent)
        .field("listed", unlisted, false);
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerUpdate).changes(changes),
    )
    .await?;
    let welcome = welcome::load(&mut *tx, server_id).await?;
    let rules = rules::load(&mut *tx, server_id).await?;
    let updated = membership::load(&mut *tx, server_id, user.id).await?;
    tx.commit().await?;
    if before.is_some() || afk_moved {
        access::announce(&state, server_id).await;
    } else {
        access::publish_changed(&state, server_id).await;
    }
    if server.default_notify_level != member.server.default_notify_level {
        notifications::settings::announce_server_default(&state, server_id);
    }
    Ok(Json(UpdatedServer {
        server: updated.into(),
        welcome,
        rules,
    }))
}

/// Owner only. Members, categories, channels and invites go with it. A
/// blocked server can still be deleted.
async fn delete_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let member = membership::load_even_blocked(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;

    let deleted = remove(&mut tx, server_id).await?;
    deleted.revoke(&state).await?;
    tx.commit().await?;
    deleted.finish(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

/// A server [`remove`] deleted in a transaction not committed yet: what
/// its members held, for after the commit.
pub(crate) struct ServerRemoval {
    server_id: Uuid,
    members: Vec<Uuid>,
    channel_ids: Vec<Uuid>,
    images: Vec<String>,
    /// The token hashes of its bots (GEL-292), deleted with it.
    bots: Vec<Vec<u8>>,
}

/// Deletes the server in the caller's transaction, which holds its row
/// exclusively, and queues its icon and banner for removal.
pub(crate) async fn remove(
    tx: &mut sqlx::PgConnection,
    server_id: Uuid,
) -> Result<ServerRemoval, ApiError> {
    let members: Vec<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM server_members WHERE server_id = $1")
            .bind(server_id)
            .fetch_all(&mut *tx)
            .await?;
    let channel_ids = moderation::channel_ids(tx, server_id).await?;
    let (bots, mut images) = bots::before_server_removal(tx, server_id).await?;
    let (icon, banner): (Option<String>, Option<String>) =
        sqlx::query_as("DELETE FROM servers WHERE id = $1 RETURNING icon_url, banner_url")
            .bind(server_id)
            .fetch_one(&mut *tx)
            .await?;
    for (image, url) in [(ServerImage::Icon, icon), (ServerImage::Banner, banner)] {
        images.extend(image::schedule_removal(tx, image, server_id, url.as_deref()).await?);
    }
    Ok(ServerRemoval {
        server_id,
        members,
        channel_ids,
        images,
        bots,
    })
}

impl ServerRemoval {
    /// Every member loses their seat and subscriptions (`err not_found`).
    /// The owner's route runs this before its commit, so a failure keeps
    /// the server.
    pub(crate) async fn revoke(&self, state: &AppState) -> Result<(), ApiError> {
        moderation::after_removal_with(
            state,
            self.server_id,
            &self.members,
            &self.channel_ids,
            "not_found",
        )
        .await
    }

    /// After the commit: the images go and every socket rechecks.
    pub(crate) async fn finish(self, state: &AppState) {
        for key in &self.images {
            crate::avatars::discard(state, key).await;
        }
        state
            .gateway
            .announce_recheck(Recheck::Server(self.server_id))
            .await;
        session::disconnect(state, &self.bots, EndReason::Deleted).await;
        info!(server_id = %self.server_id, "server deleted");
    }
}

/// Members can leave; the owner cannot and must transfer the server
/// ([`transfer_server`]) or delete it first. A blocked server can still be
/// left.
async fn leave_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load_even_blocked(&mut *tx, server_id, user.id).await?;
    if member.role() == Role::Owner {
        return Err(ApiError::Forbidden(
            "The owner cannot leave; delete the server instead.",
        ));
    }

    sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    stats::count(&mut tx, server_id, Tally::Leave, 1).await?;
    moderation::after_removal(&state, &mut tx, server_id, &[user.id], "not_found").await?;
    publish_left(&state, server_id, user.id).await;
    tx.commit().await?;
    state.gateway.announce_recheck(Recheck::User(user.id)).await;
    info!(server_id = %server_id, user_id = %user.id, "member left");
    Ok(StatusCode::NO_CONTENT)
}

/// A member leaving on their own: the server's other members drop them
/// from their lists at once (GEL-22). Sent before the commit, while the
/// leave holds the server row, like the kick's and ban's events: a join's
/// event waits for the row ([`publish_joined`]), so it cannot follow this
/// one, and a rejoin's event comes after it. A server event
/// `{"t": "c", "i": <user>, "d": {"k": "l"}}`, next to the join's `"j"`.
/// Not the removal event `t: "d"`: released clients read a server `t: "d"`
/// for their own id as "you were removed", and the leaver's sockets on
/// other API processes can still be on the topic until their recheck lands.
/// Older clients ignore a server `t: "c"` event that is not `"j"`.
/// Best effort, like the other server events: a client that misses it
/// loses the member on its next detail read.
async fn publish_left(state: &AppState, server_id: Uuid, user_id: Uuid) {
    if let Err(err) = publish_server(
        state,
        server_id,
        EventKind::C,
        Some(user_id),
        Some(serde_json::json!({ "k": "l" })),
    )
    .await
    {
        warn!(error = err.code(), %server_id, "member left event not published");
    }
}

/// Owner only: another member becomes the owner (#519 §4.1). The previous
/// owner stays a member with the base role plus the roles they already
/// hold. A blocked server cannot be transferred (`load` answers
/// `403 server_blocked`); it can still be deleted.
async fn transfer_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TransferBody>,
) -> Result<Json<ServerView>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;

    let raw = body.user_id.as_deref().map(str::trim).unwrap_or_default();
    let target_id = match raw.parse::<Uuid>() {
        _ if raw.is_empty() => Err("required"),
        Ok(id) if id != user.id => Ok(id),
        _ => Err("invalid"),
    }
    .map_err(|code| ApiError::Validation(FieldErrors::from([("user_id", code)])))?;
    let server = hand_over(&mut tx, server_id, target_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    // The former owner now holds only the base role and their own roles.
    if access::former_owner_lost_voice(&mut tx, server_id, user.id).await? {
        state
            .gateway
            .revoke_voice_access(&[user.id], server_id)
            .await?;
    }
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerTransfer).user(target_id),
    )
    .await?;
    tx.commit().await?;
    announce_owner(&state, server_id, user.id, target_id).await;
    Ok(Json(Membership { server, ..member }.into()))
}

/// Makes `target_id` the owner of `server_id`, in the caller's transaction,
/// which holds the server row exclusively. `None` when the target is no
/// member or cannot sign in; `409 user_deactivated` when its owner
/// deactivated it (GEL-287). The former owner stays a member.
pub(crate) async fn hand_over(
    tx: &mut sqlx::PgConnection,
    server_id: Uuid,
    target_id: Uuid,
) -> Result<Option<ServerRow>, ApiError> {
    // An account under deletion has left every server already; one that is
    // being deleted right now is waited for. A disabled account cannot sign
    // in to manage the server, so it is refused like a non-member.
    if !directory::is_member(tx, server_id, target_id).await? {
        return Ok(None);
    }
    match account_usable(tx, target_id).await? {
        Usable::Yes => {}
        Usable::No => return Ok(None),
        Usable::Deactivated => return Err(ApiError::UserDeactivated),
    }
    // The owner holds every flag; a timeout would come back with a handover
    // away from them.
    sqlx::query("DELETE FROM server_timeouts WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    // The rules were the former owner's: they are not asked to accept them.
    sqlx::query(
        "UPDATE server_members m \
         SET rules_accepted_version = s.rules_version, rules_accepted_at = NULL \
         FROM servers s \
         WHERE s.id = $1 AND m.server_id = s.id AND m.user_id = s.owner_id \
           AND m.rules_accepted_version IS DISTINCT FROM s.rules_version",
    )
    .bind(server_id)
    .execute(&mut *tx)
    .await?;
    Ok(Some(
        sqlx::query_as::<_, ServerRow>(concat!(
            "UPDATE servers AS s SET owner_id = $2, updated_at = now() WHERE s.id = $1 \
             RETURNING ",
            server_columns!()
        ))
        .bind(server_id)
        .bind(target_id)
        .fetch_one(&mut *tx)
        .await?,
    ))
}

/// After a [`hand_over`] committed: every socket of the server rechecks,
/// members learn the new owner (`k: "o"`), who hears how many requests to
/// join wait.
pub(crate) async fn announce_owner(state: &AppState, server_id: Uuid, from: Uuid, to: Uuid) {
    state
        .gateway
        .announce_recheck(Recheck::Server(server_id))
        .await;
    if let Err(err) = publish_server(
        state,
        server_id,
        EventKind::E,
        None,
        Some(serde_json::json!({ "k": "o", "owner_id": to })),
    )
    .await
    {
        warn!(error = err.code(), %server_id, "ownership event not published");
    }
    crate::directory::requests::publish_queue(state, server_id).await;
    info!(server_id = %server_id, %from, %to, "server ownership transferred");
}

/// Key-share locks the account's row until commit unless it is under
/// deletion (`users.deleted_at`). The deletion takes the row `FOR UPDATE`,
/// so whichever comes second waits and then sees the other's result.
pub(crate) async fn account_alive(
    tx: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR KEY SHARE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(found.is_some())
}

/// Whether the owner of `user_id` deactivated the account (GEL-287):
/// nothing new reaches it, no DM and no friend request (`409
/// user_deactivated`). After [`account_alive`], which waits for a
/// deactivation in progress.
pub(crate) async fn deactivated(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND deactivated_at IS NOT NULL)",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

/// Whether an account can take over a server ([`account_usable`]).
enum Usable {
    Yes,
    /// Under deletion, or disabled by an operator: like no member at all.
    No,
    /// Deactivated by its owner (GEL-287).
    Deactivated,
}

/// [`account_alive`] for an account that must also be able to sign in:
/// not disabled by an operator (`users.disabled_at`), which wins, nor
/// deactivated by its owner. A share lock, as disabling takes the row only
/// `FOR NO KEY UPDATE`: a key-share lock would not wait for it and could
/// hand the server to an account being disabled.
async fn account_usable(tx: &mut sqlx::PgConnection, user_id: Uuid) -> Result<Usable, ApiError> {
    let found: Option<(bool, bool)> = sqlx::query_as(
        "SELECT disabled_at IS NOT NULL, deactivated_at IS NOT NULL FROM users \
         WHERE id = $1 AND deleted_at IS NULL AND kind = 'person' FOR SHARE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(match found {
        None | Some((true, _)) => Usable::No,
        Some((false, true)) => Usable::Deactivated,
        Some((false, false)) => Usable::Yes,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sqlx::PgPool;

    use super::*;
    use crate::gateway::Topic;

    fn state(pool: PgPool) -> AppState {
        let config = crate::Config::from_source(|key| match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".into()),
            "REDIS_URL" => Some(std::env::var("REDIS_URL").unwrap()),
            _ => None,
        })
        .unwrap();
        AppState::with_pool(&config, pool).unwrap()
    }

    async fn user(pool: &PgPool, name: &str) -> Uuid {
        crate::auth::user::insert(
            pool,
            &format!("{name}@example.test"),
            name,
            "unused",
            Default::default(),
        )
        .await
        .unwrap()
        .id
    }

    /// The member events (`k`) about `user` on the server's topic, oldest
    /// first.
    async fn member_events(state: &AppState, server_id: Uuid, user: Uuid) -> Vec<String> {
        let mut log = state
            .gateway
            .load_log(Topic::of(server_id, None))
            .await
            .unwrap();
        log.sort_by_key(|event| event.n);
        log.into_iter()
            .filter(|event| event.i == Some(user))
            .map(|event| event.d.as_ref().unwrap()["k"].as_str().unwrap().to_owned())
            .collect()
    }

    /// GEL-68: a leave (kick, ban) holds the server row while it removes the
    /// member and publishes its event. The event of a join that committed
    /// before it, still on its way, waits for that, finds the member gone
    /// and sends nothing: the members never get "l" and then "j".
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn a_late_join_event_never_follows_the_leave(pool: PgPool) {
        let state = state(pool.clone());
        let ada = user(&pool, "ada").await;
        let lena = user(&pool, "lena").await;
        let server_id: Uuid = sqlx::query_scalar(
            "INSERT INTO servers (name, owner_id, member_permissions) \
             VALUES ('Keller', $1, $2) RETURNING id",
        )
        .bind(ada)
        .bind(Permissions::DEFAULT_MEMBER.bits())
        .fetch_one(&pool)
        .await
        .unwrap();
        // Lena's join has committed; its event is still to go.
        sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1, $2), ($1, $3)")
            .bind(server_id)
            .bind(ada)
            .bind(lena)
            .execute(&pool)
            .await
            .unwrap();

        // Her second tab leaves the way `leave_server` does: the row, the
        // removal, the event, and the commit last.
        let mut leave = membership::lock_server(&pool, server_id, true)
            .await
            .unwrap();
        sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2")
            .bind(server_id)
            .bind(lena)
            .execute(&mut *leave)
            .await
            .unwrap();
        publish_left(&state, server_id, lena).await;

        let joined = tokio::spawn({
            let state = state.clone();
            async move { publish_joined(&state, server_id, lena).await }
        });
        // The join's event waits for the leave holding the server. No
        // deadline: a loaded host only takes longer to get there (GEL-488).
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            if waiting > 0 {
                break;
            }
            assert!(
                !joined.is_finished(),
                "the join's event ended without waiting for the server's row"
            );
            // A poll interval, not a deadline.
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(member_events(&state, server_id, lena).await, ["l"]);
        assert!(
            !joined.is_finished(),
            "the join's event waits for the leave holding the server"
        );
        leave.commit().await.unwrap();
        joined.await.unwrap();

        assert_eq!(member_events(&state, server_id, lena).await, ["l"]);
    }
}
