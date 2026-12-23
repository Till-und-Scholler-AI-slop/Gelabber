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

impl Mode {
    /// The Gelabber theme of this mode.
    fn default_theme(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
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
/// of the three. A client that knows no gradients draws the first colour.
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
            light: Mode::Light.default_theme().into(),
            dark: Mode::Dark.default_theme().into(),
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

    fn validate(&self, version: u8) -> Result<(), ApiError> {
        let mut ids = HashSet::new();
        let pair_fits = self.system.as_ref().is_none_or(|pair| {
            self.mode_of(&pair.light) == Some(Mode::Light)
                && self.mode_of(&pair.dark) == Some(Mode::Dark)
        });
        let valid = self.version == version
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

/// What clients from before version 2 read and write at `/api/me/themes`:
/// version 1 of the document. They refuse every field and id they do not
/// know (remove in v0.33).
mod v1 {
    use super::*;

    /// The built-ins that came with version 2.
    const UNKNOWN: &[&str] = &[
        "light-dark-sidebars",
        "high-contrast-light",
        "high-contrast-dark",
    ];

    /// The mode of a built-in that version 1 clients do not know.
    pub(super) fn unknown_builtin(id: &str) -> Option<Mode> {
        builtin_mode(id).filter(|_| UNKNOWN.contains(&id))
    }

    /// `doc` without what version 1 has no place for.
    pub(super) fn view(mut doc: ThemeDocument) -> ThemeDocument {
        doc.version = 1;
        doc.system = None;
        doc.use_server_accents = None;
        if let Some(mode) = unknown_builtin(&doc.active) {
            doc.active = mode.default_theme().into();
        }
        for theme in &mut doc.custom_themes {
            theme.version = 1;
            theme.colors.sidebar_text = None;
            theme.colors.sidebar_muted = None;
            theme.gradients = None;
        }
        doc
    }

    /// `sent`, a version 1 document, as the successor of `stored`: what its
    /// client was not shown stays, as far as it still fits.
    pub(super) fn merge(mut sent: ThemeDocument, stored: ThemeDocument) -> ThemeDocument {
        sent.version = 2;
        for theme in &mut sent.custom_themes {
            if let Some(old) = stored.custom_themes.iter().find(|t| t.id == theme.id) {
                theme.version = old.version;
                theme.colors.sidebar_text = old.colors.sidebar_text.clone();
                theme.colors.sidebar_muted = old.colors.sidebar_muted.clone();
                theme.gradients = old.gradients.clone();
            }
        }
        // The client deleted a theme of the pair, or changed its mode.
        let mut pair = stored.system.clone().unwrap_or_default();
        for (id, mode) in [(&mut pair.light, Mode::Light), (&mut pair.dark, Mode::Dark)] {
            if sent.mode_of(id) != Some(mode) {
                *id = mode.default_theme().into();
            }
        }
        sent.system = Some(pair);
        sent.use_server_accents = stored.use_server_accents;
        let active = stored.active.clone();
        if sent.active == view(stored).active {
            sent.active = active;
        }
        sent
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me/themes", get(read_v1).put(write_v1))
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
    doc.validate(2)?;
    Ok(Json(save(&state, user.id, doc).await?))
}

async fn read_v1(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<ThemeDocument>, ApiError> {
    Ok(Json(v1::view(load(&state, user.id).await?)))
}

async fn write_v1(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(doc): Body<ThemeDocument>,
) -> Result<Json<ThemeDocument>, ApiError> {
    // Version 1 has no pair, no switch for server accents, no sidebar colours,
    // no gradients and not the newer built-ins.
    if doc.system.is_some()
        || doc.use_server_accents.is_some()
        || v1::unknown_builtin(&doc.active).is_some()
        || doc.custom_themes.iter().any(|t| t.version != 1)
    {
        return Err(invalid());
    }
    doc.validate(1)?;
    let stored = load(&state, user.id).await?;
    if stored.revision != doc.revision {
        return Err(ApiError::ThemeConflict);
    }
    // `save` compares the revision again, so what was merged is what it replaces.
    let saved = save(&state, user.id, v1::merge(doc, stored)).await?;
    Ok(Json(v1::view(saved)))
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
