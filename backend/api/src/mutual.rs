//! What a viewer and the person whose profile they open share (GEL-102):
//! since when they are friends, the servers both are in and the friends both
//! have. Part of `GET /api/users/{id}` for whoever reads the card whole
//! (`crate::card_whole!`); everyone else gets the empty [`Mutual`].
//!
//! Only what the viewer has themselves appears: their own servers and their
//! own friends.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, postgres::PgRow};
use uuid::Uuid;

use crate::error::ApiError;
use crate::friends::Person;

/// The longest list a profile carries.
pub const SHOWN: i64 = 20;

/// The first [`SHOWN`] by name, and how many come after them.
#[derive(Debug, Serialize)]
pub struct Shared<T> {
    pub items: Vec<T>,
    pub more: i64,
}

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            more: 0,
        }
    }
}

#[derive(Debug, Serialize, FromRow)]
pub struct MutualServer {
    pub id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Mutual {
    /// `None` unless the two are friends.
    pub friends_since: Option<DateTime<Utc>>,
    pub mutual_servers: Shared<MutualServer>,
    pub mutual_friends: Shared<Person>,
}

/// A row of a list query, with how many rows it has without its `LIMIT`.
#[derive(FromRow)]
struct Counted<T> {
    #[sqlx(flatten)]
    item: T,
    total: i64,
}

impl<T> From<Vec<Counted<T>>> for Shared<T> {
    fn from(rows: Vec<Counted<T>>) -> Self {
        let total = rows.first().map_or(0, |row| row.total);
        let items: Vec<T> = rows.into_iter().map(|row| row.item).collect();
        Self {
            more: total - items.len() as i64,
            items,
        }
    }
}

/// What `viewer` and `person`, two accounts, share.
pub async fn between(
    conn: &mut PgConnection,
    viewer: Uuid,
    person: Uuid,
) -> Result<Mutual, ApiError> {
    let friends_since = sqlx::query_scalar(
        "SELECT created_at FROM friendships \
         WHERE user_low = LEAST($1, $2) AND user_high = GREATEST($1, $2)",
    )
    .bind(viewer)
    .bind(person)
    .fetch_optional(&mut *conn)
    .await?;
    let mutual_servers = shared(
        conn,
        "SELECT s.id, s.name, s.icon_url, count(*) OVER () AS total \
         FROM server_members a \
         JOIN server_members b ON b.server_id = a.server_id AND b.user_id = $2 \
         JOIN servers s ON s.id = a.server_id \
         WHERE a.user_id = $1 \
         ORDER BY lower(s.name), s.id LIMIT $3",
        viewer,
        person,
    )
    .await?;
    // Nobody a block stands between and either of the two: a list would tell
    // one of them about the other's friendship with someone they cut off.
    let mutual_friends = shared(
        conn,
        "SELECT u.id, u.name, u.username, u.avatar_url, u.name_font, u.name_color, \
                count(*) OVER () AS total \
         FROM friendships mine \
         JOIN users u ON u.id = CASE WHEN mine.user_low = $1 THEN mine.user_high \
                                     ELSE mine.user_low END \
         JOIN friendships theirs ON theirs.user_low = LEAST($2, u.id) \
                                AND theirs.user_high = GREATEST($2, u.id) \
         WHERE (mine.user_low = $1 OR mine.user_high = $1) \
           AND u.deleted_at IS NULL AND u.deactivated_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM user_blocks b \
                           WHERE (b.blocker_id = u.id AND b.blocked_id IN ($1, $2)) \
                              OR (b.blocked_id = u.id AND b.blocker_id IN ($1, $2))) \
         ORDER BY lower(u.name), u.id LIMIT $3",
        viewer,
        person,
    )
    .await?;
    Ok(Mutual {
        friends_since,
        mutual_servers,
        mutual_friends,
    })
}

async fn shared<T>(
    conn: &mut PgConnection,
    sql: &'static str,
    viewer: Uuid,
    person: Uuid,
) -> Result<Shared<T>, ApiError>
where
    T: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let rows: Vec<Counted<T>> = sqlx::query_as(sql)
        .bind(viewer)
        .bind(person)
        .bind(SHOWN)
        .fetch_all(conn)
        .await?;
    Ok(rows.into())
}
