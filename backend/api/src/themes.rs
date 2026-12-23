//! Private, revision-checked account themes. Theme data never contains executable CSS.
use crate::{
    AppState, auth::session::CurrentUser, error::ApiError, gateway::protocol::UserFrame, json::Body,
};
use axum::{
    Router,
    extract::{DefaultBodyLimit, State},
    response::Json,
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Light,
    Dark,
}

/// "System" takes one theme for each mode ([`SystemPair`]).
const SYSTEM: &str = "system";

const BUILTINS: &[(&str, Mode)] = &[
    ("dark", Mode::Dark),
    ("light", Mode::Light),
    ("light-dark-sidebars", Mode::Light),
    ("high-contrast-light", Mode::Light),
    ("high-contrast-dark", Mode::Dark),
    ("catppuccin", Mode::Dark),
    ("catppuccin-latte", Mode::Light),
    ("nord", Mode::Dark),
    ("gruvbox", Mode::Dark),
    ("tokyo-night", Mode::Dark),
    ("everforest", Mode::Dark),
    ("kanagawa", Mode::Dark),
    ("rose-pine", Mode::Light),
    ("flexoki-light", Mode::Light),
    ("osaka-jade", Mode::Dark),
    ("matte-black", Mode::Dark),
    ("ristretto", Mode::Dark),
];

fn builtin_mode(id: &str) -> Option<Mode> {
    BUILTINS.iter().find(|(b, _)| *b == id).map(|(_, m)| *m)
}

/// Version 2 may carry sidebar colours and gradients, version 1 has neither.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Theme {
    version: u8,
    id: String,
    name: String,
    mode: Mode,
    style: String,
    colors: Colors,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gradients: Option<Gradients>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Colors {
    background: String,
    panel: String,
    surface: String,
    rail: String,
    text: String,
    muted: String,
    accent: String,
    border: String,
    /// Text on the sidebars (`panel`, `rail`) in place of `text` and
    /// `muted`: both or neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sidebar_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sidebar_muted: Option<String>,
}

/// Where the colour of an area runs into a second one (GEL-229); at least one
/// of the three.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Gradients {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background: Option<Gradient>,
    /// The channel list and the member list, from `panel`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sidebar: Option<Gradient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accent: Option<Gradient>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Gradient {
    to: String,
    /// In degrees, as CSS counts them: 0 runs upwards, 90 to the right.
    angle: u8,
}

impl Gradients {
    fn is_valid(&self) -> bool {
        let mut given = [&self.background, &self.sidebar, &self.accent]
            .into_iter()
            .flatten()
            .peekable();
        given.peek().is_some()
            && given.all(|g| is_color(&g.to) && [0, 45, 90, 135, 180].contains(&g.angle))
    }
}

/// The theme "System" shows while the device is light and while it is dark.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SystemPair {
    light: String,
    dark: String,
}

impl Default for SystemPair {
    fn default() -> Self {
        Self {
            light: "light".into(),
            dark: "dark".into(),
        }
    }
}

/// An account's themes. Stored as version 2; a row from before it is
/// version 1, without the two optional fields, and becomes version 2 with the
/// next save ([`ThemeDocument::fill`]).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ThemeDocument {
    version: u8,
    revision: i64,
    active: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    system: Option<SystemPair>,
    /// Whether the accent colour of a server replaces the theme's own while
    /// the account is in it (GEL-232).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    use_server_accents: Option<bool>,
    custom_themes: Vec<Theme>,
}

impl Default for ThemeDocument {
    fn default() -> Self {
        Self {
            version: 2,
            revision: 0,
            active: "dark".into(),
            system: Some(SystemPair::default()),
            use_server_accents: Some(true),
            custom_themes: vec![],
        }
    }
}

fn invalid() -> ApiError {
    ApiError::BadRequest("Invalid theme document".into())
}

pub(crate) fn is_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

impl Theme {
    fn is_valid(&self) -> bool {
        let id = self
            .id
            .strip_prefix("custom-")
            .and_then(|s| Uuid::parse_str(s).ok());
        let c = &self.colors;
        let sidebars = match (&c.sidebar_text, &c.sidebar_muted) {
            (None, None) => self.version == 1 || self.version == 2,
            (Some(text), Some(muted)) => self.version == 2 && is_color(text) && is_color(muted),
            _ => false,
        };
        let gradients = self
            .gradients
            .as_ref()
            .is_none_or(|g| self.version == 2 && g.is_valid());
        sidebars
            && gradients
            && id.is_some()
            && self.id.len() == 43
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= 60
            && !self.name.chars().any(char::is_control)
            && ["clear", "soft", "terminal"].contains(&self.style.as_str())
            && [
                &c.background,
                &c.panel,
                &c.surface,
                &c.rail,
                &c.text,
                &c.muted,
                &c.accent,
                &c.border,
            ]
            .into_iter()
            .all(|value| is_color(value))
    }
}

impl ThemeDocument {
    /// Gives what version 2 has and `self` leaves out its default.
    fn fill(&mut self) {
        self.system.get_or_insert_default();
        self.use_server_accents.get_or_insert(true);
    }

    fn mode_of(&self, id: &str) -> Option<Mode> {
        builtin_mode(id).or_else(|| {
            self.custom_themes
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.mode)
        })
    }

    fn validate(&self) -> Result<(), ApiError> {
        let mut ids = HashSet::new();
        let pair_fits = self.system.as_ref().is_none_or(|pair| {
            self.mode_of(&pair.light) == Some(Mode::Light)
                && self.mode_of(&pair.dark) == Some(Mode::Dark)
        });
        let valid = self.version == 2
            && (0..9_007_199_254_740_991).contains(&self.revision)
            && self.custom_themes.len() <= 50
            && self
                .custom_themes
                .iter()
                .all(|t| t.is_valid() && ids.insert(t.id.as_str()))
            && (self.active == SYSTEM || self.mode_of(&self.active).is_some())
            && pair_fits;
        if valid { Ok(()) } else { Err(invalid()) }
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me/themes/v2", get(read).put(write))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<ThemeDocument>, ApiError> {
    Ok(Json(load(&state, user.id).await?))
}

async fn write(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(mut doc): Body<ThemeDocument>,
) -> Result<Json<ThemeDocument>, ApiError> {
    doc.fill();
    doc.validate()?;
    Ok(Json(save(&state, user.id, doc).await?))
}

async fn load(state: &AppState, user_id: Uuid) -> Result<ThemeDocument, ApiError> {
    let row: Option<(i64, Value)> =
        sqlx::query_as("SELECT revision, document FROM account_themes WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    let Some((revision, value)) = row else {
        return Ok(ThemeDocument::default());
    };
    let mut doc: ThemeDocument =
        serde_json::from_value(value).map_err(|e| ApiError::Internal(e.to_string()))?;
    // Keep the database revision authoritative.
    doc.revision = revision;
    doc.version = 2;
    doc.fill();
    Ok(doc)
}

/// Stores `doc` in place of the revision it names, and tells the account's
/// other devices.
async fn save(
    state: &AppState,
    user_id: Uuid,
    mut doc: ThemeDocument,
) -> Result<ThemeDocument, ApiError> {
    let previous = doc.revision;
    doc.revision += 1;
    let value = serde_json::to_value(&doc).map_err(|e| ApiError::Internal(e.to_string()))?;
    // Creation and updates each atomically compare the caller's revision.
    let revision: Option<i64> = if previous == 0 {
        sqlx::query_scalar("INSERT INTO account_themes (user_id, revision, document) VALUES ($1, 1, $2) ON CONFLICT (user_id) DO NOTHING RETURNING revision")
            .bind(user_id).bind(value).fetch_optional(&state.db).await?
    } else {
        sqlx::query_scalar("UPDATE account_themes SET revision = revision + 1, document = $2, updated_at = now() WHERE user_id = $1 AND revision = $3 RETURNING revision")
            .bind(user_id).bind(value).bind(previous).fetch_optional(&state.db).await?
    };
    doc.revision = revision.ok_or(ApiError::ThemeConflict)?;
    if let Err(error) = state
        .gateway
        .publish_user(user_id, &UserFrame::Themes { n: doc.revision })
        .await
    {
        tracing::debug!(error = error.code(), "themes not announced");
    }
    Ok(doc)
}
