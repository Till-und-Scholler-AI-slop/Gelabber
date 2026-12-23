//! A server's whiteboard (GEL-284, docs/native/ui-whiteboard.md): its
//! elements as the API has them and the routes that read and write them.
//! The copy a client keeps is `store/whiteboard.rs`.

use reqwest::Method;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::models::lenient_list;
use crate::{ApiError, Http};

/// Coordinates go from minus this to this.
pub const BOARD_REACH: i32 = 100_000;
/// The most points of one stroke.
pub const BOARD_POINTS_MAX: usize = 1000;
/// The longest text of a note, in characters.
pub const BOARD_NOTE_MAX: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardColor {
    #[default]
    Text,
    Accent,
    Red,
    Amber,
    Green,
    Blue,
    Violet,
}

impl BoardColor {
    pub const ALL: [Self; 7] = [
        Self::Text,
        Self::Accent,
        Self::Red,
        Self::Amber,
        Self::Green,
        Self::Blue,
        Self::Violet,
    ];

    /// The colour of someone's cursor.
    pub fn of_user(user: Uuid) -> Self {
        Self::ALL[2 + usize::from(user.as_bytes()[0] % 5)]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardSize {
    S,
    #[default]
    M,
    L,
}

impl BoardSize {
    pub const ALL: [Self; 3] = [Self::S, Self::M, Self::L];

    /// The width of the stroke in board units.
    pub fn stroke(self) -> f32 {
        match self {
            Self::S => 2.0,
            Self::M => 5.0,
            Self::L => 12.0,
        }
    }
}

/// What an element is and holds: the API's `kind` and `data`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "lowercase")]
pub enum BoardShape {
    Pen {
        color: BoardColor,
        size: BoardSize,
        /// Never empty.
        #[serde(serialize_with = "flat", deserialize_with = "pairs")]
        points: Vec<[i32; 2]>,
    },
    Note {
        color: BoardColor,
        x: i32,
        y: i32,
        text: String,
    },
    Rect {
        color: BoardColor,
        size: BoardSize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    Arrow {
        color: BoardColor,
        size: BoardSize,
        x: i32,
        y: i32,
        x2: i32,
        y2: i32,
    },
}

impl BoardShape {
    pub fn color(&self) -> BoardColor {
        match *self {
            Self::Pen { color, .. }
            | Self::Note { color, .. }
            | Self::Rect { color, .. }
            | Self::Arrow { color, .. } => color,
        }
    }
}

/// `[x0, y0, x1, y1, …]`.
fn flat<S: Serializer>(points: &[[i32; 2]], ser: S) -> Result<S::Ok, S::Error> {
    ser.collect_seq(points.iter().flatten())
}

fn pairs<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<[i32; 2]>, D::Error> {
    let flat = Vec::<i32>::deserialize(de)?;
    let (points, rest) = flat.as_chunks::<2>();
    if points.is_empty() || !rest.is_empty() {
        return Err(serde::de::Error::custom("points"));
    }
    Ok(points.to_vec())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardElement {
    pub id: Uuid,
    pub author_id: Uuid,
    /// Later ones cover earlier ones.
    pub z: i64,
    pub revision: u64,
    /// `None` for a kind or a value this client does not know: the element
    /// counts, but is not drawn.
    #[serde(flatten, deserialize_with = "known")]
    pub shape: Option<BoardShape>,
}

fn known<'de, D: Deserializer<'de>>(de: D) -> Result<Option<BoardShape>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(de)?).ok())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardRemoval {
    pub id: Uuid,
    pub revision: u64,
}

/// An answer to `GET /servers/{id}/whiteboard?since=…`: what changed after
/// `since`, the oldest change first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BoardPage {
    pub revision: u64,
    /// Removals up to this revision are not listed any more.
    pub floor: u64,
    /// Ask again with `since=revision`.
    pub more: bool,
    /// How many elements the board holds at most.
    pub limit: usize,
    #[serde(deserialize_with = "lenient_list")]
    pub elements: Vec<BoardElement>,
    #[serde(deserialize_with = "lenient_list")]
    pub removed: Vec<BoardRemoval>,
}

impl Http {
    pub async fn whiteboard(&self, server: Uuid, since: u64) -> Result<BoardPage, ApiError> {
        self.get(&format!("/servers/{server}/whiteboard?since={since}"))
            .await
    }

    /// A new element, or the caller's own one again; repeating it is safe.
    pub async fn put_board_element(
        &self,
        server: Uuid,
        id: Uuid,
        shape: &BoardShape,
    ) -> Result<BoardElement, ApiError> {
        self.send(Method::PUT, &element_path(server, id), shape)
            .await
    }

    /// Changes the caller's own element; `404` once it is gone.
    pub async fn change_board_element(
        &self,
        server: Uuid,
        id: Uuid,
        shape: &BoardShape,
    ) -> Result<BoardElement, ApiError> {
        self.send(Method::PATCH, &element_path(server, id), shape)
            .await
    }

    pub async fn delete_board_element(&self, server: Uuid, id: Uuid) -> Result<(), ApiError> {
        self.send_empty(Method::DELETE, &element_path(server, id))
            .await
    }

    /// Takes everything off the board; `manage_server` only.
    pub async fn clear_whiteboard(&self, server: Uuid) -> Result<(), ApiError> {
        self.send_empty(Method::DELETE, &format!("/servers/{server}/whiteboard"))
            .await
    }
}

fn element_path(server: Uuid, id: Uuid) -> String {
    format!("/servers/{server}/whiteboard/elements/{id}")
}
