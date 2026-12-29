//! Themes: the built-in palettes (theme/presets.ts), the account's theme
//! document (`/me/themes/v2`, theme/account.ts), this device's own theme
//! (theme/device.ts) and which theme the window shows, and the "Themes" area
//! (theme/ThemesPanel.tsx, ThemePreview.tsx, themes.css): gallery, large
//! preview, editor, import and export.

use std::sync::Arc;

use egui::{Color32, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{
    ApiError, Client, SystemPair, ThemeColors, ThemeDocument, ThemeGradient, ThemeGradients,
};
use gelabber_i18n::{Text, common, intl, themes as texts};
use parking_lot::Mutex;
use uuid::Uuid;

mod preview;
mod send;

use preview::Preview;
pub(crate) use preview::{escape as escape_preview, keep_file, shows_draft, try_on_file};
use send::{SendDialog, Sent};

use super::color_field::{self, ColorEdit};
use super::controls::{self, Confirm, Picked, Status};
use super::op_pending;
use crate::app::AppCtx;
use crate::gradient::{Angle, Area, Gradient, Gradients};
use crate::icons::{self, Icon};
use crate::task::{Pending, poll};
use crate::text::{self, Block, TextStyle};
use crate::theme::{self, BaseColors, Definition, Mode, SidebarInk, Style, Theme, corner, hex};
use crate::widgets::{Button, ButtonVariant, Link, eased, focus_ring, keyboard_focus, link};

const MAX_THEMES: usize = 50;
const MAX_IMPORT_BYTES: usize = 64 * 1024;

// ---------------------------------------------------------------- presets

fn colors(v: [u32; 8]) -> BaseColors {
    BaseColors {
        background: hex(v[0]),
        panel: hex(v[1]),
        surface: hex(v[2]),
        rail: hex(v[3]),
        text: hex(v[4]),
        muted: hex(v[5]),
        accent: hex(v[6]),
        border: hex(v[7]),
        sidebars: None,
    }
}

fn def(id: &str, name: &str, mode: Mode, style: Style, c: [u32; 8]) -> Definition {
    Definition {
        id: id.into(),
        name: name.into(),
        mode,
        style,
        colors: colors(c),
        gradients: Gradients::default(),
    }
}

/// The high-contrast preset to offer in place of `shown` (GEL-248): the
/// system asks for more contrast, the theme has not got it, and nobody said
/// "not now" since.
fn contrast_offer(ctx: &egui::Context, shown: &Definition) -> Option<Definition> {
    (crate::platform::contrast::system(ctx) == Some(true)
        && !shown.is_high_contrast()
        && !super::prefs::get(ctx).contrast_hint_dismissed)
        .then(|| Definition::high_contrast(shown.mode))
}

/// `BUILTIN_THEMES`, contrast already fixed (computed once); the
/// Gelabber presets named in the current interface language.
pub fn presets() -> Vec<Definition> {
    static PRESETS: std::sync::OnceLock<Vec<Definition>> = std::sync::OnceLock::new();
    let mut all = PRESETS.get_or_init(build_presets).clone();
    for d in &mut all {
        match d.id.as_str() {
            "dark" => d.name = texts::preset_dark().into(),
            "light" => d.name = texts::preset_light().into(),
            "light-dark-sidebars" => d.name = texts::preset_light_dark_sidebars().into(),
            "high-contrast-light" => d.name = texts::preset_high_contrast_light().into(),
            "high-contrast-dark" => d.name = texts::preset_high_contrast_dark().into(),
            _ => {}
        }
    }
    all
}

fn build_presets() -> Vec<Definition> {
    use Mode::{Dark, Light};
    use Style::{Clear, Soft, Terminal};
    [
        Definition::dark(),
        Definition::light(),
        Definition::light_dark_sidebars(),
        Definition::high_contrast(Light),
        Definition::high_contrast(Dark),
        def(
            "catppuccin",
            "Catppuccin",
            Dark,
            Soft,
            [
                0x1e1e2e, 0x161622, 0x313244, 0x101019, 0xcdd6f4, 0xbac2de, 0x89b4fa, 0x45475a,
            ],
        ),
        def(
            "catppuccin-latte",
            "Catppuccin Latte", // i18n-ok
            Light,
            Soft,
            [
                0xeff1f5, 0xe3e4e8, 0xdce0e8, 0xd7d8dc, 0x4c4f69, 0x5c5f77, 0x1e66f5, 0xccd0da,
            ],
        ),
        def(
            "nord",
            "Nord",
            Dark,
            Clear,
            [
                0x2e3440, 0x222730, 0x3b4252, 0x191c23, 0xd8dee9, 0xadb5c4, 0x81a1c1, 0x434c5e,
            ],
        ),
        def(
            "gruvbox",
            "Gruvbox",
            Dark,
            Terminal,
            [
                0x282828, 0x1e1e1e, 0x3c3836, 0x161616, 0xd4be98, 0xbdae93, 0x7daea3, 0x504945,
            ],
        ),
        def(
            "tokyo-night",
            "Tokyo Night", // i18n-ok
            Dark,
            Clear,
            [
                0x1a1b26, 0x13141c, 0x24283b, 0x0e0e14, 0xa9b1d6, 0xb4bee6, 0x7aa2f7, 0x292e42,
            ],
        ),
        def(
            "everforest",
            "Everforest",
            Dark,
            Soft,
            [
                0x2d353b, 0x21272c, 0x343f44, 0x181d20, 0xd3c6aa, 0x9da9a0, 0x7fbbb3, 0x3d484d,
            ],
        ),
        def(
            "kanagawa",
            "Kanagawa",
            Dark,
            Terminal,
            [
                0x1f1f28, 0x17171e, 0x223249, 0x111116, 0xdcd7ba, 0xc8c093, 0xdcd7ba, 0x363646,
            ],
        ),
        def(
            "rose-pine",
            "Rosé Pine Dawn", // i18n-ok
            Light,
            Soft,
            [
                0xfaf4ed, 0xede7e1, 0xf2e9e1, 0xe1dbd5, 0x575279, 0x6e6a86, 0x56949f, 0xdfdad9,
            ],
        ),
        def(
            "flexoki-light",
            "Flexoki Light", // i18n-ok
            Light,
            Clear,
            [
                0xfffcf0, 0xf2efe4, 0xe6e4d9, 0xe5e2d8, 0x100f0f, 0x403e3c, 0x205ea6, 0xcecdc3,
            ],
        ),
        def(
            "osaka-jade",
            "Osaka Jade", // i18n-ok
            Dark,
            Terminal,
            [
                0x111c18, 0x0c1512, 0x23372b, 0x090f0d, 0xc1c497, 0xd6d5bc, 0x509475, 0x32473b,
            ],
        ),
        def(
            "matte-black",
            "Matte Black", // i18n-ok
            Dark,
            Clear,
            [
                0x121212, 0x0d0d0d, 0x1e1e1e, 0x090909, 0xbebebe, 0x8a8a8d, 0xe68e0d, 0x2a2a2a,
            ],
        ),
        def(
            "ristretto",
            "Ristretto",
            Dark,
            Soft,
            [
                0x2c2525, 0x211b1b, 0x3d2f2a, 0x181414, 0xe6d9db, 0xc3b7b8, 0xf38d70, 0x403e41,
            ],
        ),
    ]
    .into_iter()
    .map(theme::fixed)
    .collect()
}

/// `builtinTheme`: the preset, or "Gelabber Dunkel".
pub fn preset(id: &str) -> Definition {
    presets()
        .into_iter()
        .find(|t| t.id == id)
        .unwrap_or_else(Definition::dark)
}

/// The light and the dark theme of the account, as the device says.
const SYSTEM: &str = "system";

/// The desktop's own colours ([`desktop_theme`]). Never in the account's
/// document: other devices have another desktop, or none.
const DESKTOP: &str = "desktop";

// ------------------------------------------------------------ conversion

pub(crate) fn parse_hex(s: &str) -> Option<Color32> {
    super::card::safe_color(Some(s))
}

pub(crate) fn hex_of(c: Color32) -> String {
    super::card::color_hex(c)
}

/// A stored theme as a definition; `None` for a malformed one.
pub fn definition_of(t: &gelabber_client::Theme) -> Option<Definition> {
    let c = &t.colors;
    // `Some(None)`: an area without a gradient; `None`: a malformed one.
    let gradient = |area| match t.gradients.as_ref().and_then(|g| stored_gradient(g, area)) {
        Some(g) => Some(Some(Gradient {
            to: parse_hex(&g.to)?,
            angle: Angle::from_degrees(g.angle)?,
        })),
        None => Some(None),
    };
    Some(Definition {
        id: t.id.clone(),
        name: t.name.clone(),
        mode: if t.mode == "light" {
            Mode::Light
        } else {
            Mode::Dark
        },
        style: match t.style.as_str() {
            "soft" => Style::Soft,
            "terminal" => Style::Terminal,
            _ => Style::Clear,
        },
        colors: BaseColors {
            background: parse_hex(&c.background)?,
            panel: parse_hex(&c.panel)?,
            surface: parse_hex(&c.surface)?,
            rail: parse_hex(&c.rail)?,
            text: parse_hex(&c.text)?,
            muted: parse_hex(&c.muted)?,
            accent: parse_hex(&c.accent)?,
            border: parse_hex(&c.border)?,
            sidebars: match (&c.sidebar_text, &c.sidebar_muted) {
                (Some(text), Some(muted)) => Some(SidebarInk {
                    text: parse_hex(text)?,
                    muted: parse_hex(muted)?,
                }),
                (None, None) => None,
                _ => return None,
            },
        },
        gradients: Gradients {
            background: gradient(Area::Background)?,
            sidebar: gradient(Area::Sidebar)?,
            accent: gradient(Area::Accent)?,
        },
    })
}

fn stored_gradient(g: &ThemeGradients, area: Area) -> Option<&ThemeGradient> {
    match area {
        Area::Background => g.background.as_ref(),
        Area::Sidebar => g.sidebar.as_ref(),
        Area::Accent => g.accent.as_ref(),
    }
}

/// `t` with `gradient` on one area, or `None` for its flat colour
/// (model.ts `withGradient`).
fn with_gradient(t: &mut gelabber_client::Theme, area: Area, gradient: Option<ThemeGradient>) {
    let mut all = t.gradients.take().unwrap_or_default();
    match area {
        Area::Background => all.background = gradient,
        Area::Sidebar => all.sidebar = gradient,
        Area::Accent => all.accent = gradient,
    }
    t.gradients = (all != ThemeGradients::default()).then_some(all);
    t.version = version_of(t);
}

/// Colours of the sidebars and gradients need version 2.
fn version_of(t: &gelabber_client::Theme) -> u8 {
    if t.colors.sidebar_text.is_some() || t.gradients.is_some() {
        2
    } else {
        1
    }
}

pub fn stored_of(d: &Definition) -> gelabber_client::Theme {
    let c = &d.colors;
    let gradient = |g: Gradient| ThemeGradient {
        to: hex_of(g.to),
        angle: g.angle.degrees(),
    };
    let mut t = gelabber_client::Theme {
        version: 1,
        id: d.id.clone(),
        name: d.name.clone(),
        mode: if d.mode == Mode::Light {
            "light"
        } else {
            "dark"
        }
        .into(),
        style: match d.style {
            Style::Clear => "clear",
            Style::Soft => "soft",
            Style::Terminal => "terminal",
        }
        .into(),
        colors: ThemeColors {
            background: hex_of(c.background),
            panel: hex_of(c.panel),
            surface: hex_of(c.surface),
            rail: hex_of(c.rail),
            text: hex_of(c.text),
            muted: hex_of(c.muted),
            accent: hex_of(c.accent),
            border: hex_of(c.border),
            sidebar_text: c.sidebars.map(|ink| hex_of(ink.text)),
            sidebar_muted: c.sidebars.map(|ink| hex_of(ink.muted)),
        },
        gradients: d.gradients.any().then(|| ThemeGradients {
            background: d.gradients.background.map(gradient),
            sidebar: d.gradients.sidebar.map(gradient),
            accent: d.gradients.accent.map(gradient),
        }),
    };
    t.version = version_of(&t);
    t
}

/// Where the desktop's own colours come from.
#[derive(Clone, Debug, PartialEq)]
pub enum DesktopSource {
    /// Omarchy's current theme, by its name.
    Omarchy(String),
    /// The KDE colour scheme.
    Kde,
    /// Gelabber Dunkel or Hell with the desktop's accent colour.
    Accent,
}

impl DesktopSource {
    /// The line on the desktop's card.
    fn hint(&self) -> String {
        match self {
            Self::Omarchy(name) => texts::system_source_omarchy(name),
            Self::Kde => texts::system_source_kde().into(),
            Self::Accent => texts::system_source_accent().into(),
        }
    }
}

/// The desktop's own colours as a theme: its palette (Omarchy's current
/// theme, as the preset of the same name where Gelabber has one; the KDE
/// colour scheme), else Gelabber Dunkel or Hell with its accent colour.
/// `None` on a desktop that says no more than light or dark.
pub fn desktop_theme(ctx: &egui::Context) -> Option<(Definition, DesktopSource)> {
    match theme::desktop_palette(ctx) {
        Some(theme::DesktopPalette::Omarchy { slug, colors }) => {
            // Gelabber's own presets are no Omarchy themes.
            let own = [
                "dark",
                "light",
                "light-dark-sidebars",
                "high-contrast-light",
                "high-contrast-dark",
            ]
            .contains(&slug.as_str());
            let known = presets().into_iter().find(|t| t.id == slug && !own);
            let d = known.unwrap_or_else(|| theme::fixed(colors));
            let name = d.name.clone();
            Some((d, DesktopSource::Omarchy(name)))
        }
        Some(theme::DesktopPalette::Kde(d)) => Some((theme::fixed(d), DesktopSource::Kde)),
        None => {
            let accent = theme::os_accent(ctx)?;
            let mut d = preset(if theme::system_dark(ctx) {
                "dark"
            } else {
                "light"
            });
            d.colors.accent = accent;
            Some((theme::fixed(d), DesktopSource::Accent))
        }
    }
}

/// A preset or a custom theme of `doc`.
fn find(doc: &ThemeDocument, id: &str) -> Option<Definition> {
    presets().into_iter().find(|t| t.id == id).or_else(|| {
        let custom = doc.custom_themes.iter().find(|t| t.id == id)?;
        definition_of(custom)
    })
}

/// Both themes of "System", the light one first.
pub fn system_themes(doc: &ThemeDocument) -> [Definition; 2] {
    [
        find(doc, &doc.system.light).unwrap_or_else(Definition::light),
        find(doc, &doc.system.dark).unwrap_or_else(Definition::dark),
    ]
}

/// The definition behind a theme id: "system" takes the account's light or
/// dark theme, as the device says; so does "desktop" on a device whose
/// desktop has no colours of its own any more.
fn resolve(ctx: &egui::Context, doc: &ThemeDocument, id: &str) -> Definition {
    if id == DESKTOP
        && let Some((d, _)) = desktop_theme(ctx)
    {
        return d;
    }
    if id == SYSTEM || id == DESKTOP {
        let [light, dark] = system_themes(doc);
        return if theme::system_dark(ctx) { dark } else { light };
    }
    find(doc, id).unwrap_or_else(Definition::dark)
}

/// The name of `id` as the gallery says it.
pub fn theme_name(doc: &ThemeDocument, id: &str) -> String {
    match id {
        SYSTEM => texts::system_name().into(),
        DESKTOP => texts::desktop_name().into(),
        _ => find(doc, id).map_or_else(|| texts::preset_dark().into(), |t| t.name),
    }
}

// ---------------------------------------------------------------- device

/// This device's own theme (theme/device.ts), or `None` while it follows
/// the account: also when it is a custom theme the account no longer has.
pub fn own_theme(ctx: &egui::Context, doc: &ThemeDocument) -> Option<String> {
    super::prefs::get(ctx)
        .device_theme
        .clone()
        .filter(|id| id == SYSTEM || id == DESKTOP || find(doc, id).is_some())
}

fn set_own_theme(ctx: &egui::Context, id: Option<String>) {
    super::prefs::update(ctx, |p| p.device_theme = id);
    ctx.request_repaint();
}

/// Applies `id` where this device takes its theme from: here only, or for
/// the whole account. The desktop's colours are always for here.
pub fn choose_theme(ctx: &egui::Context, app: &AppCtx, doc: &ThemeDocument, id: &str) -> bool {
    if id != DESKTOP && own_theme(ctx, doc).is_none() {
        return change(ctx, app, Op::Apply(id.to_owned()));
    }
    set_own_theme(ctx, Some(id.to_owned()));
    true
}

/// Saves a custom theme for the account and applies it, by the same rule.
/// One whose gradient is hard to read on, kept from a file or while it was
/// tried on, is saved with its contrast improved.
fn save_theme(ctx: &egui::Context, app: &AppCtx, mut t: gelabber_client::Theme) -> bool {
    t.name = t.name.trim().to_owned();
    if let Some(d) = definition_of(&t).filter(|d| !theme::can_save(d)) {
        t = stored_of(&theme::fixed(d));
    }
    let here = own_theme(ctx, &sync_state(ctx, app).doc).map(|_| t.id.clone());
    let op = Op::Save {
        theme: Box::new(t),
        keep_active: here.is_some(),
    };
    let saved = change(ctx, app, op);
    if saved && here.is_some() {
        set_own_theme(ctx, here);
    }
    saved
}

/// A theme chosen in "Darstellung" shows, whatever was tried on: also the
/// one in use already.
pub fn pick_theme(ctx: &egui::Context, app: &AppCtx, doc: &ThemeDocument, id: &str) {
    preview::end(ctx);
    if own_theme(ctx, doc).as_deref().unwrap_or(&doc.active) != id {
        choose_theme(ctx, app, doc, id);
    }
}

// ------------------------------------------------------------------ sync

/// A change to the account's themes (`Operation` of account.ts).
#[derive(Clone, Debug)]
pub enum Op {
    Apply(String),
    Save {
        theme: Box<gelabber_client::Theme>,
        /// Only stored, while this device shows a theme of its own.
        keep_active: bool,
    },
    System(SystemPair),
    /// "Use server accent colours" (GEL-232).
    ServerAccents(bool),
    Delete(String),
}

fn apply_op(doc: &ThemeDocument, op: &Op) -> Result<ThemeDocument, String> {
    let mut next = doc.clone();
    match op {
        Op::Save {
            theme: t,
            keep_active,
        } => {
            next.custom_themes.retain(|x| x.id != t.id);
            if next.custom_themes.len() >= MAX_THEMES {
                return Err(texts::error_too_many().into());
            }
            next.custom_themes.push((**t).clone());
            if !keep_active {
                next.active = t.id.clone();
            }
        }
        Op::Delete(id) => {
            next.custom_themes.retain(|x| &x.id != id);
            if &next.active == id {
                next.active = "dark".into();
            }
        }
        Op::System(pair) => next.system = pair.clone(),
        Op::ServerAccents(on) => next.use_server_accents = *on,
        Op::Apply(id) => next.active = id.clone(),
    }
    let is = |id: &str, mode| find(&next, id).is_some_and(|t| t.mode == mode);
    let (light, dark) = (
        is(&next.system.light, Mode::Light),
        is(&next.system.dark, Mode::Dark),
    );
    if matches!(op, Op::Save { .. } | Op::Delete(_)) {
        // A theme "System" shows is gone, or changed its mode.
        let default = SystemPair::default();
        if !light {
            next.system.light = default.light;
        }
        if !dark {
            next.system.dark = default.dark;
        }
    } else if !(light && dark) {
        return Err(texts::error_unavailable().into());
    }
    if next.active != SYSTEM && find(&next, &next.active).is_none() {
        return Err(texts::error_unavailable().into());
    }
    Ok(next)
}

#[derive(Default)]
struct Sync {
    /// The document as changed here, ahead of the server.
    local: Option<ThemeDocument>,
    pending: Option<Op>,
    saving: bool,
    error: Option<String>,
    reload: Option<Pending<Result<ThemeDocument, ApiError>>>,
    /// Reapply `pending` on the reloaded document ("Erneut anwenden").
    reapply: bool,
    /// The definition last put on the window.
    shown: Option<(Definition, theme::Saturation)>,
    /// The theme tried on, in place of the one in use.
    preview: Option<Preview>,
    /// Themes sent to a conversation, until they are there.
    sent: Vec<Sent>,
    /// The client's account epoch this belongs to.
    epoch: Option<u64>,
}

fn sync(ctx: &egui::Context) -> Arc<Mutex<Sync>> {
    let id = Id::unique("gelabber-theme-sync");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(Sync::default())))
            .clone()
    })
}

/// A fresh sync for another account; the theme on the window stays until
/// that account's document arrives.
pub fn forget(ctx: &egui::Context) {
    let shared = sync(ctx);
    let mut s = shared.lock();
    s.forget();
}

impl Sync {
    fn forget(&mut self) {
        let shown = self.shown.take();
        *self = Sync {
            shown,
            ..Sync::default()
        };
    }

    /// A sign-out or another account (a new store epoch) starts afresh: the
    /// last one's local document, save and error are not this one's.
    fn follow_account(&mut self, epoch: u64) {
        if self.epoch.is_some_and(|e| e != epoch) {
            self.forget();
        }
        self.epoch = Some(epoch);
    }
}

/// What the pages read about the account's themes.
pub struct SyncView {
    pub doc: ThemeDocument,
    pub saving: bool,
    pub error: Option<String>,
    /// Loaded and not stuck on an unsynced change.
    pub ready: bool,
    pub pending: bool,
}

fn poll_sync(client: &Client, s: &mut Sync) {
    s.follow_account(client.with_state(|st| st.epoch()));
    let state = client.with_state(|st| st.op("themes").cloned());
    match state {
        Some(gelabber_client::OpState::Done) => {
            client.clear_op("themes");
            s.saving = false;
            s.pending = None;
            s.local = None;
            s.error = None;
        }
        Some(gelabber_client::OpState::Failed(e)) => {
            client.clear_op("themes");
            s.saving = false;
            s.error = Some(if e.status() == Some(409) {
                texts::error_conflict().into()
            } else {
                texts::error_offline().into()
            });
        }
        _ => {}
    }
    if let Some(result) = poll(&mut s.reload) {
        match result {
            Ok(remote) => {
                if s.reapply
                    && let Some(op) = s.pending.clone()
                {
                    s.reapply = false;
                    match apply_op(&remote, &op) {
                        Ok(next) => {
                            s.local = Some(next.clone());
                            s.saving = true;
                            s.error = None;
                            client.save_themes(next);
                        }
                        Err(e) => s.error = Some(e),
                    }
                } else {
                    s.local = Some(remote);
                    s.error = None;
                }
            }
            // theme/account.ts: a document it cannot read is the server's.
            Err(ApiError::Decode(_)) => s.error = Some(texts::error_server_format().into()),
            // The account's themes did not load with the workspace.
            Err(_) => s.error = Some(texts::error_load_failed().into()),
        }
    }
}

/// The document as changed here, or the account's once another device
/// changed it since.
fn effective(client: &Client, s: &Sync) -> Option<ThemeDocument> {
    client.with_state(|st| newest(st.themes.as_ref(), s).cloned())
}

fn newest<'a>(account: Option<&'a ThemeDocument>, s: &'a Sync) -> Option<&'a ThemeDocument> {
    let here = s.local.as_ref();
    account
        .filter(|doc| here.is_none_or(|h| s.pending.is_none() && doc.revision > h.revision))
        .or(here)
}

pub fn sync_state(ctx: &egui::Context, app: &AppCtx) -> SyncView {
    let shared = sync(ctx);
    let mut s = shared.lock();
    poll_sync(app.client, &mut s);
    let doc = effective(app.client, &s);
    let loaded = doc.is_some();
    // The workspace loaded without them: say so, and offer the reload.
    let missing = !loaded && s.reload.is_none() && app.client.with_state(|st| st.bootstrapped);
    SyncView {
        doc: doc.unwrap_or_default(),
        saving: s.saving || op_pending(app, "themes"),
        error: s
            .error
            .clone()
            .or_else(|| missing.then(|| texts::error_load_failed().into())),
        ready: loaded && s.pending.is_none() && s.reload.is_none(),
        pending: s.pending.is_some(),
    }
}

/// `changeTheme`: applied here at once, then saved to the account.
pub fn change(ctx: &egui::Context, app: &AppCtx, op: Op) -> bool {
    let shared = sync(ctx);
    let mut s = shared.lock();
    s.follow_account(app.client.with_state(|st| st.epoch()));
    let Some(doc) = effective(app.client, &s) else {
        return false;
    };
    if s.saving || s.pending.is_some() {
        return false;
    }
    match apply_op(&doc, &op) {
        Ok(next) => {
            s.local = Some(next.clone());
            s.pending = Some(op);
            s.saving = true;
            s.error = None;
            app.client.save_themes(next);
            true
        }
        Err(e) => {
            s.error = Some(if e.is_empty() {
                texts::error_save_failed().into()
            } else {
                e
            });
            false
        }
    }
}

/// "Erneut versuchen" / "Erneut anwenden": reload, then resend a pending change.
pub(super) fn retry(ctx: &egui::Context, app: &AppCtx) {
    let shared = sync(ctx);
    let mut s = shared.lock();
    s.reapply = s.pending.is_some();
    let http = app.client.http().clone();
    s.reload = Some(Pending::spawn(
        app.client,
        async move { http.themes().await },
    ));
}

/// "Gespeicherten Stand laden": drop the local change and reload.
fn discard_pending(ctx: &egui::Context, app: &AppCtx) {
    {
        let shared = sync(ctx);
        let mut s = shared.lock();
        s.pending = None;
        s.local = None;
        s.error = None;
    }
    retry(ctx, app);
}

/// What themes show over every page: the bar of the one tried on, and the
/// ones on their way to a conversation.
pub fn over_pages(ctx: &egui::Context, app: &mut AppCtx) {
    send::settle(ctx, app);
    preview::bar(ctx, app);
}

/// The accent colour `server` suggests (GEL-232), unless the account
/// switched those off.
fn server_accent(client: &Client, doc: &ThemeDocument, server: Uuid) -> Option<Color32> {
    if !doc.use_server_accents {
        return None;
    }
    client.with_state(|st| {
        let server = st.server(server).filter(|s| !s.blocked)?;
        parse_hex(server.accent.as_ref()?)
    })
}

/// Puts the account's theme (or the one tried on) on the window; cheap
/// to call every frame. The shell calls it so every page follows. `server`:
/// the one that is open, whose accent colour is drawn over the theme's.
pub fn apply_theme(ctx: &egui::Context, client: &Client, server: Option<Uuid>) {
    let shared = sync(ctx);
    let mut s = shared.lock();
    poll_sync(client, &mut s);
    let doc = effective(client, &s);
    let active = doc
        .as_ref()
        .map(|doc| own_theme(ctx, doc).unwrap_or_else(|| doc.active.clone()));
    // Kept here or on another device: it is the theme in use now.
    if matches!(&s.preview, Some(Preview::Listed(id)) if active.as_ref() == Some(id)) {
        s.preview = None;
    }
    let mut accent = None;
    let wanted = match (&s.preview, doc.zip(active)) {
        (Some(Preview::File(t) | Preview::Draft(t)), _) => definition_of(t),
        (Some(Preview::Listed(id)), Some((doc, _))) => Some(resolve(ctx, &doc, id)),
        (None, Some((doc, active))) => {
            accent = server.and_then(|id| server_accent(client, &doc, id));
            Some(resolve(ctx, &doc, &active))
        }
        (_, None) => super::prefs::get(ctx)
            .theme
            .as_ref()
            .and_then(definition_of),
    };
    let Some(wanted) = wanted else { return };
    let mut drawn = wanted.clone();
    if let Some(accent) = accent {
        // `Theme::shown` makes it readable (model.ts `withAccent`).
        drawn.colors.accent = accent;
        drawn.gradients.accent = None;
    }
    let shown = (drawn, super::prefs::saturation(ctx));
    if s.shown.as_ref() == Some(&shown) {
        return;
    }
    s.shown = Some(shown.clone());
    let preview = s.preview.is_some();
    drop(s);
    theme::set(ctx, Theme::shown(shown.0, shown.1));
    // The first paint of the next start uses it (never a preview, nor a
    // server's accent).
    if !preview {
        let stored = stored_of(&wanted);
        if super::prefs::get(ctx).theme.as_ref() != Some(&stored) {
            super::prefs::update(ctx, |p| p.theme = Some(stored));
        }
    }
}

// ------------------------------------------------------------- previews

/// `ThemePreview`: the sidebar, chat and call bar of `def`'s own tokens, as
/// this device shows them.
fn paint_preview(ui: &Ui, rect: Rect, def: &Definition, small: bool, clip: Rect) {
    let t = Theme::shown(def.clone(), super::prefs::saturation(ui.ctx()));
    // The sidebar first, in its own colours if the theme has some.
    let c = &t.sidebars.as_deref().unwrap_or(&t).c;
    let painter = ui.painter().with_clip_rect(rect.intersect(clip));
    let radius = if small { 0.0 } else { t.radius.md };
    t.page_fill()
        .paint(&painter, rect, corner(radius), Stroke::NONE);
    let inner = if small { rect } else { rect.shrink(1.0) };
    let footer_h = if small { 0.0 } else { 46.0 };
    let side = Rect::from_min_size(
        inner.min,
        vec2(inner.width() * 0.3, inner.height() - footer_h),
    );
    let rad = |nw: f32, sw: f32| egui::CornerRadius {
        nw: nw as u8,
        sw: sw as u8,
        ne: 0,
        se: 0,
    };
    let sidebars = t.sidebars.as_deref().unwrap_or(&t);
    let side_radius = if small {
        rad(0.0, 0.0)
    } else {
        rad(radius - 1.0, 0.0)
    };
    sidebars
        .sidebar_fill()
        .paint(&painter, side, side_radius, Stroke::NONE);
    crate::widgets::rule_v(&painter, c.border, side.right() - 1.0, side.y_range());
    let f = |px: f32, small_px: f32| if small { small_px } else { px };
    let style = |size: f32, weight: f32| TextStyle::new(size, weight, 1.5);
    let clip = painter.with_clip_rect(side.shrink2(vec2(0.0, 0.0)).intersect(painter.clip_rect()));
    let pad_x = f(10.0, 6.0);
    let mut y = side.top() + f(16.0, 10.0);
    let x = side.left() + pad_x;
    let gap = f(15.0, 7.0);
    let line = |s: &str, st: TextStyle, color: Color32, pos: Pos2| {
        Block::single(ui, s, st, color).paint(&clip, pos);
    };
    line("Gelabber", style(f(16.0, 8.0), 700.0), c.text, pos2(x, y)); // i18n-ok
    y += style(f(16.0, 8.0), 700.0).line_px() + gap;
    let small_st = style(f(10.0, 5.0), 400.0);
    line(texts::preview_channels(), small_st, c.muted, pos2(x, y));
    y += small_st.line_px() + gap;
    // The selected "Übersicht" row.
    let sel_st = style(f(11.0, 6.0), 700.0);
    let (py, px) = (f(8.0, 4.0), f(5.0, 2.0));
    let sel = Rect::from_min_size(
        pos2(x, y),
        vec2(
            side.width() - 2.0 * pad_x - 1.0,
            sel_st.line_px() + 2.0 * py,
        ),
    );
    clip.rect_filled(sel, corner(t.radius.sm), c.selected);
    let icon = f(12.0, 7.0);
    icons::paint(
        &clip,
        Icon::Chat,
        pos2(x + px, sel.center().y - icon / 2.0),
        icon,
        c.accent_text,
    );
    line(
        texts::preview_overview(),
        sel_st,
        c.accent_text,
        pos2(x + px + icon + 4.0, y + py),
    );
    y += sel.height() + gap;
    for (ic, label) in [
        (Icon::Hash, texts::preview_general()),
        (Icon::Speaker, texts::preview_living_room()),
    ] {
        let center = y + small_st.line_px() / 2.0;
        icons::paint(&clip, ic, pos2(x, center - icon / 2.0), icon, c.muted);
        line(label, small_st, c.muted, pos2(x + icon + 4.0, y));
        y += small_st.line_px() + gap;
    }
    // Chat.
    let c = &t.c;
    let chat = Rect::from_min_max(
        pos2(side.right(), inner.top()),
        pos2(inner.right(), side.bottom()),
    );
    let clip = painter.with_clip_rect(chat.intersect(painter.clip_rect()));
    let pad = f(14.0, 8.0);
    let x = chat.left() + pad;
    let mut y = chat.top() + pad;
    let head = style(f(12.0, 7.0), 700.0);
    let hicon = f(12.0, 7.0);
    icons::paint(
        &clip,
        Icon::Hash,
        pos2(x, y + head.line_px() / 2.0 - hicon / 2.0),
        hicon,
        c.text,
    );
    Block::single(ui, texts::preview_general(), head, c.text)
        .paint(&clip, pos2(x + hicon + 4.0, y));
    y += head.line_px();
    if !small {
        y += 4.0;
        Block::single(ui, texts::preview_topic(), style(10.0, 400.0), c.muted)
            .paint(&clip, pos2(x, y));
        y += 15.0;
    }
    y += f(16.0, 7.0);
    let sample = |minute| {
        intl::format_time(&intl::DateTime {
            year: 2026,
            month: 1,
            day: 1,
            weekday: 3,
            hour: 18,
            minute,
        })
    };
    let (asked, answered) = (sample(42), sample(43));
    let question = ("MA", "Mara", asked.as_str(), texts::preview_question());
    let answer = (
        texts::preview_you_initials(),
        texts::preview_you(),
        answered.as_str(),
        texts::preview_answer(),
    );
    let msgs: &[(&str, &str, &str, &str)] = if small {
        &[question]
    } else {
        &[question, answer]
    };
    let msg = style(f(11.0, 6.0), 400.0);
    let ava = style(f(9.0, 5.0), 400.0);
    let apad = f(7.0, 4.0);
    for (initials, name, time, body) in msgs {
        let ab = Block::single(ui, initials, ava, c.text);
        let abox = Rect::from_min_size(
            pos2(x, y),
            vec2(ab.width() + 2.0 * apad, ava.line_px() + 2.0 * apad),
        );
        clip.rect_filled(abox, corner(t.radius.md), c.surface);
        ab.paint(&clip, pos2(x + apad, y + apad));
        let tx = abox.right() + f(8.0, 4.0);
        let nb = Block::single(ui, name, msg.weight(700.0), c.text);
        nb.paint(&clip, pos2(tx, y));
        if !small {
            let tb = Block::single(ui, time, style(9.0, 400.0), c.muted);
            tb.paint(&clip, pos2(tx + nb.width() + 3.0, y + 2.0));
        }
        Block::single(ui, body, msg, c.text).paint(&clip, pos2(tx, y + msg.line_px() + 4.0));
        y += 2.0 * msg.line_px() + 4.0 + f(16.0, 7.0);
    }
    // Composer at the bottom.
    let comp = style(f(10.0, 5.0), 400.0);
    let cpad = f(9.0, 5.0);
    let ch = comp.line_px() + 2.0 * cpad + 2.0;
    let crect = Rect::from_min_size(
        pos2(x, chat.bottom() - pad - ch),
        vec2(chat.width() - 2.0 * pad, ch),
    );
    clip.rect(
        crect,
        corner(t.radius.sm),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    Block::single(ui, texts::preview_composer(), comp, c.muted).paint(
        &clip,
        pos2(crect.left() + 1.0 + cpad, crect.top() + 1.0 + cpad),
    );
    let send = Block::single(ui, texts::preview_send(), comp.weight(700.0), c.accent_text);
    send.paint(
        &clip,
        pos2(
            crect.right() - 1.0 - cpad - send.width(),
            crect.top() + 1.0 + cpad,
        ),
    );
    if !small {
        let foot = Rect::from_min_max(pos2(inner.left(), side.bottom()), inner.max);
        painter.rect_filled(
            foot,
            egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: (radius - 1.0) as u8,
                se: (radius - 1.0) as u8,
            },
            c.panel,
        );
        crate::widgets::rule_h(&painter, c.border, foot.x_range(), foot.top());
        let fs = style(10.0, 400.0);
        let cy = foot.top() + 1.0 + 10.0 + 12.5;
        painter.circle_filled(pos2(foot.left() + 10.0 + 3.0, cy), 3.0, c.online);
        Block::single(ui, texts::preview_connected(), fs, c.text).paint(
            &painter,
            pos2(foot.left() + 10.0 + 6.0 + 4.0, cy - fs.line_px() / 2.0),
        );
        let pill = Block::single(ui, texts::preview_mic_on(), fs.weight(500.0), c.accent_ink);
        let prect = Rect::from_min_size(
            pos2(foot.right() - 10.0 - pill.width() - 16.0, cy - 12.5),
            vec2(pill.width() + 16.0, 25.0),
        );
        t.accent_fill()
            .paint(&painter, prect, corner(t.radius.sm), Stroke::NONE);
        pill.paint(&painter, pos2(prect.left() + 8.0, prect.top() + 5.0));
    }
    if !small {
        painter.rect_stroke(
            rect,
            corner(radius),
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
    }
}

// ----------------------------------------------------------------- panel

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Light,
    Dark,
    Own,
}

#[derive(Default)]
pub struct PanelState {
    filter: Filter,
    draft: Option<gelabber_client::Theme>,
    baseline: Option<gelabber_client::Theme>,
    /// The fields of [`COLOR_LABELS`], then of [`Area::ALL`].
    editing: [ColorEdit; COLOR_LABELS.len() + Area::ALL.len()],
    notice: Status,
    importing: Option<Picked>,
    keep_after_save: Option<&'static str>,
    /// The draft or card to open once "discard?" was answered yes.
    after_discard: Option<Box<Pending2>>,
    /// The theme the open question "delete?" names: another device can
    /// change the selection under it.
    deleting: Option<String>,
    sending: Option<SendDialog>,
    /// The workbench's height last frame, for its sticky stop.
    bench_h: f32,
}

/// What waits behind the draft-discard question.
enum Pending2 {
    Open(Box<gelabber_client::Theme>, bool),
    Choose(String),
    /// The high-contrast theme of the hint.
    Use(String),
    Close,
}

impl PanelState {
    pub fn draft_dirty(&self) -> bool {
        match (&self.draft, &self.baseline) {
            (Some(d), Some(b)) => d != b,
            (Some(_), None) => true,
            _ => false,
        }
    }

    pub fn drop_draft(&mut self) {
        self.draft = None;
        self.baseline = None;
    }
}

/// The editor's colours; from [`OWN_SIDEBARS`] on those of the sidebars.
const COLOR_LABELS: [Text; 10] = [
    texts::color_background,
    texts::color_panel,
    texts::color_surface,
    texts::color_rail,
    texts::color_text,
    texts::color_muted,
    texts::color_accent,
    texts::color_border,
    texts::color_sidebar_text,
    texts::color_sidebar_muted,
];
const OWN_SIDEBARS: usize = 8;

fn color_slot(c: &mut ThemeColors, i: usize) -> &mut String {
    match i {
        0 => &mut c.background,
        1 => &mut c.panel,
        2 => &mut c.surface,
        3 => &mut c.rail,
        4 => &mut c.text,
        5 => &mut c.muted,
        6 => &mut c.accent,
        7 => &mut c.border,
        8 => c.sidebar_text.get_or_insert_with(|| c.text.clone()),
        _ => c.sidebar_muted.get_or_insert_with(|| c.muted.clone()),
    }
}

/// `t` with its own sidebar text, starting from its text, or without.
fn with_own_sidebars(t: &mut gelabber_client::Theme, own: bool) {
    let c = &mut t.colors;
    c.sidebar_text = own.then(|| c.text.clone());
    c.sidebar_muted = own.then(|| c.muted.clone());
    t.version = version_of(t);
}

fn custom_id() -> String {
    format!("custom-{}", uuid::Uuid::new_v4())
}

fn copy_theme(d: &Definition) -> gelabber_client::Theme {
    let mut t = stored_of(d);
    t.id = custom_id();
    let name: String = d.name.chars().take(48).collect();
    t.name = texts::copy_name(&name);
    t
}

/// `importTheme`: the strict format of `isTheme`, with a fresh id.
fn import_theme(bytes: &[u8]) -> Result<gelabber_client::Theme, String> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(texts::error_file_too_large().into());
    }
    let invalid = || texts::error_invalid_format().to_owned();
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| texts::error_invalid_json().to_owned())?;
    let obj = value.as_object().ok_or_else(invalid)?;
    let mut keys = vec!["version", "id", "name", "mode", "style", "colors"];
    if obj.contains_key("gradients") {
        keys.push("gradients");
    }
    if obj.len() != keys.len() || !keys.iter().all(|k| obj.contains_key(*k)) {
        return Err(invalid());
    }
    let mut t: gelabber_client::Theme =
        serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    let name_ok = !t.name.trim().is_empty()
        && t.name.chars().count() <= 60
        && !t
            .name
            .chars()
            .any(|c| (c as u32) < 32 || (127..=159).contains(&(c as u32)));
    // Version 1 has no sidebar colours; version 2 has both or neither.
    let own_sidebars = t.colors.sidebar_text.is_some() && t.version == 2;
    let colors = if own_sidebars { 10 } else { 8 };
    let colors_ok = obj["colors"].as_object().is_some_and(|c| c.len() == colors);
    // Nothing in them that this format does not know.
    let gradients_ok = obj.get("gradients").is_none_or(|given| {
        t.version == 2
            && t.gradients.as_ref() != Some(&ThemeGradients::default())
            && serde_json::to_value(&t.gradients).is_ok_and(|known| known == *given)
    });
    if ![1, 2].contains(&t.version)
        || t.id.len() > 80
        || !name_ok
        || !["dark", "light"].contains(&t.mode.as_str())
        || !["clear", "soft", "terminal"].contains(&t.style.as_str())
        || !colors_ok
        || !gradients_ok
        || definition_of(&t).is_none()
    {
        return Err(invalid());
    }
    t.id = custom_id();
    Ok(t)
}

/// The end of a theme file's name: only such a file is read for its card.
const FILE_ENDING: &str = ".gelabber-theme.json";

/// Whether a file in a chat may be a theme (theme/themeFile.ts).
pub(crate) fn named_like_theme(filename: &str, size: i64) -> bool {
    filename.to_lowercase().ends_with(FILE_ENDING) && size <= MAX_IMPORT_BYTES as i64
}

/// The theme in a file's text, with how it looks; `None` where it is none.
pub(crate) fn theme_in(text: &str) -> Option<(gelabber_client::Theme, Definition)> {
    let t = import_theme(text.as_bytes()).ok()?;
    let d = definition_of(&t)?;
    Some((t, d))
}

/// `t` as a file: its name and its bytes.
fn theme_file(t: &gelabber_client::Theme) -> (String, Vec<u8>) {
    let name: String = t
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let json = serde_json::to_vec_pretty(t).unwrap_or_default();
    (format!("{name}{FILE_ENDING}"), json)
}

fn export_theme(ctx: &egui::Context, t: &gelabber_client::Theme) {
    let (name, bytes) = theme_file(t);
    controls::save_file(ctx, texts::action_export_title(), &name, bytes);
}

/// Settings area "Themes".
pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut PanelState, viewport: Rect) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let sync_view = sync_state(&ctx, app);
    let doc = sync_view.doc.clone();
    // What this device shows: its own theme, else the account's.
    let own = own_theme(&ctx, &doc);
    let active = own.clone().unwrap_or_else(|| doc.active.clone());
    let selected = match preview::current(&ctx) {
        Some(Preview::Listed(id)) => id,
        _ => active.clone(),
    };
    let all: Vec<Definition> = presets()
        .into_iter()
        .chain(doc.custom_themes.iter().filter_map(definition_of))
        .collect();
    let desktop = desktop_theme(&ctx);
    let chosen = resolve(&ctx, &doc, &selected);
    let blocked = sync_view.saving || !sync_view.ready;
    let can_create = can_create(&doc);

    // Answers and finished work.
    if let Some(slot) = &s.importing {
        let done = slot.lock().take();
        if let Some(file) = done {
            s.importing = None;
            if let Some((bytes, _)) = file {
                match import_theme(&bytes) {
                    Ok(t) => open_draft(&ctx, s, t, true),
                    Err(e) => s.notice.error(ui, e),
                }
            }
        }
    }
    if let Some(yes) = controls::answer(&ctx, "theme-discard")
        && let Some(next) = s.after_discard.take().filter(|_| yes)
    {
        match *next {
            Pending2::Open(t, new) => open_draft(&ctx, s, *t, new),
            Pending2::Choose(id) => try_on(&ctx, s, id, &active),
            Pending2::Close => {
                s.drop_draft();
                preview::end_draft(&ctx);
            }
            Pending2::Use(id) => use_theme(ui, app, s, &doc, &id),
        }
    }
    if let Some(yes) = controls::answer(&ctx, "theme-delete")
        && let Some(id) = s.deleting.take().filter(|_| yes)
        && change(&ctx, app, Op::Delete(id.clone()))
    {
        if own.as_ref() == Some(&id) {
            set_own_theme(&ctx, None);
        }
        preview::end(&ctx);
        s.keep_after_save = Some(texts::notice_deleted());
    }
    if let Some(true) = controls::answer(&ctx, "theme-account") {
        discard_pending(&ctx, app);
    }
    if let Some(message) = s.keep_after_save
        && !sync_view.saving
    {
        s.keep_after_save = None;
        if sync_view.error.is_none() {
            s.notice.success(ui, message);
        } else {
            s.notice.error(ui, common::not_saved());
        }
    }

    let width = ui.available_width();
    // Toolbar.
    controls::row(ui, 8.0, 32.0, |ui| {
        if ui
            .add(
                Button::new(texts::action_copy())
                    .small()
                    .disabled(!can_create || blocked),
            )
            .clicked()
        {
            let t = copy_theme(&chosen);
            ask_open(&ctx, s, t, true);
        }
        if ui
            .add(
                Button::new(texts::action_import())
                    .small()
                    .disabled(!can_create || blocked),
            )
            .clicked()
            && s.importing.is_none()
        {
            s.importing = Some(controls::pick_file(
                &ctx,
                texts::action_import_label(),
                &["*.json"],
            ));
        }
    });
    // Sync box.
    if sync_view.saving {
        status_box(ui, "sync", texts::sync_saving(), None);
    } else if let Some(error) = &sync_view.error {
        status_box(
            ui,
            "sync",
            error,
            Some(&mut |ui| {
                let label = if sync_view.pending {
                    texts::action_retry_apply()
                } else {
                    common::try_again()
                };
                if ui.add(Button::new(label).small()).clicked() {
                    retry(&ctx, app);
                }
                if sync_view.pending
                    && ui
                        .add(Button::new(texts::action_load_saved()).small())
                        .clicked()
                {
                    controls::ask(
                        &ctx,
                        Confirm::danger(
                            "theme-account",
                            texts::discard_pending_title(),
                            Some(texts::discard_pending_message()),
                            texts::action_load_saved(),
                        ),
                    );
                }
            }),
        );
    }
    if let Some(offer) = contrast_offer(&ctx, &resolve(&ctx, &doc, &active)) {
        let mut wanted = false;
        status_box(
            ui,
            "contrast",
            texts::contrast_hint_text(),
            Some(&mut |ui| {
                let label = texts::contrast_hint_use(&offer.name);
                wanted = ui
                    .add(Button::new(&label).small().disabled(blocked))
                    .clicked();
                if ui
                    .add(Button::new(texts::contrast_hint_dismiss()).small().ghost())
                    .clicked()
                {
                    super::prefs::update(&ctx, |p| p.contrast_hint_dismissed = true);
                }
            }),
        );
        if wanted && s.draft_dirty() {
            s.after_discard = Some(Box::new(Pending2::Use(offer.id)));
            ask_discard(&ctx);
        } else if wanted {
            use_theme(ui, app, s, &doc, &offer.id);
        }
    }
    ui.add_space(8.0);
    let mut here = own.is_some();
    let what = if here {
        texts::device_on(&theme_name(&doc, &doc.active))
    } else {
        texts::device_off().into()
    };
    if controls::switch_row_open(
        ui,
        "device-theme",
        texts::device_label(),
        Some(&what),
        &mut here,
        false,
    ) {
        set_own_theme(&ctx, here.then(|| active.clone()));
        if selected != active {
            preview::end(&ctx);
        }
        s.notice.clear();
    }
    let mut on = doc.use_server_accents;
    if controls::switch_row_open(
        ui,
        "server-accents",
        texts::server_accents_label(),
        Some(texts::server_accents_hint()),
        &mut on,
        blocked,
    ) {
        if change(&ctx, app, Op::ServerAccents(on)) {
            s.keep_after_save = Some(common::saved());
        } else {
            s.notice.error(ui, common::not_saved());
        }
    }
    if s.notice.current(ui).is_some() {
        ui.add_space(12.0);
        s.notice.ui(ui, width);
    }
    ui.add_space(20.0);
    let filters = [
        texts::filter_all(),
        texts::filter_light(),
        texts::filter_dark(),
        texts::filter_own(),
    ];
    let order = [Filter::All, Filter::Light, Filter::Dark, Filter::Own];
    let current = order.iter().position(|f| *f == s.filter).unwrap_or(0);
    if let Some(i) = controls::chips(ui, "theme-filter", &filters, current, 32.0, None) {
        s.filter = order[i];
    }
    ui.add_space(16.0);

    // Gallery and workbench.
    let top = ui.cursor().min;
    let bench_w = 340.0_f32.min((width - 24.0) / 2.0).max(280.0);
    let gallery_w = width - 24.0 - bench_w;
    let card_w = (gallery_w - 12.0) / 2.0;
    let card_h = 2.0 + PICTURE_H + FACE_TEXT_H;
    let mut options: Vec<(String, Option<Definition>)> = Vec::new();
    if s.filter == Filter::All {
        options.push((SYSTEM.into(), None));
        if desktop.is_some() || active == DESKTOP {
            options.push((DESKTOP.into(), None));
        }
    }
    for t in &all {
        let keep = match s.filter {
            Filter::All => true,
            Filter::Own => t.id.starts_with("custom-"),
            Filter::Light => t.mode == Mode::Light,
            Filter::Dark => t.mode == Mode::Dark,
        };
        if keep {
            options.push((t.id.clone(), Some(t.clone())));
        }
    }
    let mut focused = None;
    for (i, (id, def)) in options.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let rect = Rect::from_min_size(
            pos2(top.x + col * (card_w + 12.0), top.y + row * (card_h + 12.0)),
            vec2(card_w, card_h),
        );
        let wid = Id::unique(("gelabber-theme-card", id));
        let response = ui.interact(rect, wid, Sense::click());
        if response.has_focus() {
            focused = Some(i);
        }
        let is_sel = *id == selected;
        let fill = eased(&ctx, wid, response.hovered(), c.panel, c.hover);
        let painter = ui.painter();
        if response.has_focus() && keyboard_focus(&ctx) {
            focus_ring(painter, rect, theme.radius.md, &theme);
        }
        painter.rect(
            rect,
            corner(theme.radius.md),
            fill,
            Stroke::NONE,
            StrokeKind::Inside,
        );
        match def {
            Some(d) => paint_face(ui, rect.shrink(1.0), d, PICTURE_H),
            None => {
                let content_h = 32.0 + 9.0 + 24.0 + 9.0 + 18.0;
                let y = rect.top() + 1.0 + (card_h - 2.0 - content_h) / 2.0;
                let x = rect.left() + 19.0;
                icons::paint(ui.painter(), Icon::Screen, pos2(x, y), 32.0, c.accent_text);
                let hint = match &desktop {
                    Some((_, source)) if id == DESKTOP => source.hint(),
                    _ => texts::system_hint().into(),
                };
                let title = TextStyle::new(16.0, 700.0, 1.5);
                Block::single(ui, &theme_name(&doc, id), title, c.text)
                    .paint(ui.painter(), pos2(x, y + 41.0));
                Block::single(ui, &hint, controls::HINT, c.muted)
                    .paint(ui.painter(), pos2(x, y + 74.0));
            }
        }
        let painter = ui.painter();
        let border = if is_sel { c.accent } else { c.border_strong };
        painter.rect_stroke(
            rect,
            corner(theme.radius.md),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if is_sel {
            painter.rect_stroke(
                rect.shrink(1.0),
                corner(theme.radius.md - 1.0),
                Stroke::new(1.0, c.accent),
                StrokeKind::Inside,
            );
            let check = Rect::from_min_size(
                pos2(rect.right() - 1.0 - 8.0 - 22.0, rect.top() + 1.0 + 8.0),
                vec2(22.0, 22.0),
            );
            theme
                .accent_fill()
                .paint(painter, check, corner(11.0), Stroke::NONE);
            icons::paint_centered(painter, Icon::Check, check, 14.0, c.accent_ink);
        }
        if *id == active {
            let b = Block::single(
                ui,
                texts::gallery_active(),
                TextStyle::new(11.0, 600.0, 1.5),
                c.accent_text,
            );
            b.paint(
                painter,
                pos2(
                    rect.right() - 11.0 - b.width(),
                    rect.bottom() - 1.0 - 12.0 - 16.5,
                ),
            );
        }
        if response.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            choose(&ctx, s, id.clone(), &active);
        }
    }
    if let Some(i) = focused {
        let (prev, next) = ctx.input(|inp| {
            (
                inp.key_pressed(egui::Key::ArrowLeft) || inp.key_pressed(egui::Key::ArrowUp),
                inp.key_pressed(egui::Key::ArrowRight) || inp.key_pressed(egui::Key::ArrowDown),
            )
        });
        let n = options.len();
        let to = if prev {
            Some((i + n - 1) % n)
        } else if next {
            Some((i + 1) % n)
        } else {
            None
        };
        if let Some(to) = to {
            ui.memory_mut(|m| m.request_focus(Id::unique(("gelabber-theme-card", &options[to].0))));
            choose(&ctx, s, options[to].0.clone(), &active);
        }
    }
    let rows = options.len().div_ceil(2) as f32;
    let mut gallery_h = if rows > 0.0 {
        rows * card_h + (rows - 1.0) * 12.0
    } else {
        0.0
    };
    if s.filter == Filter::Own && doc.custom_themes.is_empty() {
        let b = Block::wrapped(
            ui,
            texts::gallery_empty(),
            TextStyle::new(13.0, 400.0, 1.6),
            c.muted,
            gallery_w,
        );
        b.paint(ui.painter(), top);
        gallery_h = b.height();
    }

    // Workbench: sticky at the top of the view.
    let bench_x = top.x + gallery_w + 24.0;
    // Sticky inside the layout row: it stops where the gallery ends.
    let last_h = s.bench_h;
    let layout_end = top.y + gallery_h.max(last_h);
    let bench_y = top
        .y
        .max(viewport.top())
        .min(layout_end - last_h)
        .max(top.y);
    let bench_rect = Rect::from_min_size(pos2(bench_x, bench_y), vec2(bench_w, 2000.0));
    let mut bench = ui.new_child(
        UiBuilder::new()
            .max_rect(bench_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    bench.spacing_mut().item_spacing = egui::Vec2::ZERO;
    workbench(&mut bench, app, s, &doc, &chosen, &selected, blocked);
    let bench_h = bench.min_rect().height();
    if (bench_h - s.bench_h).abs() > 0.5 {
        s.bench_h = bench_h;
        ctx.request_repaint();
    }
    let layout_h = gallery_h.max(bench_h);
    ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(width, layout_h)));

    if let Some(dialog) = &mut s.sending
        && !dialog.show(&ctx, app)
    {
        s.sending = None;
    }

    // Footnote.
    ui.add_space(24.0);
    let foot = TextStyle::new(13.0, 400.0, 1.6);
    let lead = if sync_view.ready && sync_view.error.is_none() {
        texts::footnote_synced()
    } else {
        texts::footnote_account()
    };
    // The lead goes before the credit's first run (plain text in both
    // languages); the link is a section of its own.
    let mut rich = text::Rich::new(foot);
    let mut link_section = None;
    for (i, piece) in gelabber_i18n::pieces(texts::footnote_credit())
        .into_iter()
        .enumerate()
    {
        if piece.tag.is_some() {
            link_section = Some(i);
        }
        let shown = if i == 0 {
            format!("{lead} {}", piece.text)
        } else {
            piece.text.to_owned()
        };
        rich = rich.push(&shown, foot, c.muted);
    }
    let rich = rich.wrap(width).layout(ui);
    let at = ui.cursor().min;
    text::show(ui, &rich);
    if let Some(r) = link_section.and_then(|i| rich.section_rect(at, i)) {
        // Under the baseline, not at the bottom of the 1.6 line box.
        link::underline(ui.painter(), foot, r.top(), r.left(), r.right(), c.muted);
        if Link::interact(ui, r, Id::unique("gelabber-omarchy"), "Omarchy").clicked() {
            crate::platform::open_link(
                ui.ctx(),
                "https://github.com/omacom/omarchy/tree/quattro/themes",
            );
        }
    }
}

/// The picture on a gallery card, and what a [`paint_face`] has under it.
const PICTURE_H: f32 = 115.0;
pub(crate) const FACE_TEXT_H: f32 = 13.0 + 19.5 + 4.0 + 18.0 + 10.0 + 14.0 + 12.0;

/// A theme on its card, in the gallery and in a chat (theme/ThemeFace.tsx):
/// the small picture of the app, `picture` high, then name, mode, style and
/// colours. `rect` is the card without its border.
pub(crate) fn paint_face(ui: &Ui, rect: Rect, d: &Definition, picture: f32) {
    let c = Theme::of(ui.ctx()).c;
    let prev = Rect::from_min_size(rect.min, vec2(rect.width(), picture));
    paint_preview(ui, prev, d, true, rect.intersect(ui.clip_rect()));
    let top = prev.bottom();
    crate::widgets::rule_h(ui.painter(), c.border_strong, rect.x_range(), top);
    let x = rect.left() + 12.0;
    crate::screens::shell::common::line(
        ui,
        &d.name,
        TextStyle::new(13.0, 700.0, 1.5),
        c.text,
        rect.width() - 24.0,
    )
    .paint(ui.painter(), pos2(x, top + 13.0));
    let mode = match d.mode {
        Mode::Dark => texts::mode_dark(),
        Mode::Light => texts::mode_light(),
    };
    let style = match d.style {
        Style::Clear => texts::style_clear(),
        Style::Soft => texts::style_soft(),
        Style::Terminal => texts::style_terminal(),
    };
    Block::single(ui, &format!("{mode} · {style}"), controls::HINT, c.muted)
        .paint(ui.painter(), pos2(x, top + 13.0 + 19.5 + 4.0));
    let y = top + 13.0 + 19.5 + 4.0 + 18.0 + 10.0;
    let shown = d.clone().faded(super::prefs::saturation(ui.ctx())).colors;
    let swatches = [shown.background, shown.surface, shown.text, shown.accent];
    for (k, color) in swatches.into_iter().enumerate() {
        let center = pos2(x + 7.0 + k as f32 * 19.0, y + 7.0);
        ui.painter().circle_filled(center, 7.0, c.border_strong);
        ui.painter().circle_filled(center, 6.0, color);
    }
}

/// Keeps the theme `id`, and says so.
fn use_theme(ui: &Ui, app: &AppCtx, s: &mut PanelState, doc: &ThemeDocument, id: &str) {
    if choose_theme(ui.ctx(), app, doc, id) {
        s.drop_draft();
        preview::end(ui.ctx());
        let message = texts::notice_applied(&theme_name(doc, id));
        s.notice.success(ui, message);
    } else {
        s.notice.error(ui, common::not_saved());
    }
}

/// `.themes-sync`: a line that is read out, in a box over the gallery, with
/// `buttons` under it.
fn status_box(ui: &mut Ui, id: &str, message: &str, buttons: Option<&mut dyn FnMut(&mut Ui)>) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    ui.add_space(16.0);
    let style = TextStyle::new(13.0, 400.0, 1.5);
    let block = Block::wrapped(ui, message, style, c.text, width - 30.0);
    let buttons_h = if buttons.is_some() { 10.0 + 32.0 } else { 0.0 };
    let h = 24.0 + 2.0 + block.height() + buttons_h;
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    ui.painter().rect(
        rect,
        corner(theme.radius.sm),
        c.panel,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let text = Rect::from_min_size(pos2(rect.left() + 15.0, rect.top() + 13.0), block.size());
    block.paint(ui.painter(), text.min);
    let status = ui.interact(
        text,
        Id::unique(("gelabber-theme-status", id)),
        Sense::hover(),
    );
    crate::widgets::announce(&status, egui::Role::Status, message);
    if let Some(buttons) = buttons {
        let at = pos2(text.left(), text.bottom() + 10.0);
        controls::place(
            ui,
            UiBuilder::new()
                .max_rect(Rect::from_min_size(at, vec2(width - 30.0, 32.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                buttons(ui);
            },
        );
    }
}

fn choose(ctx: &egui::Context, s: &mut PanelState, id: String, active: &str) {
    if s.draft_dirty() {
        s.after_discard = Some(Box::new(Pending2::Choose(id)));
        ask_discard(ctx);
        return;
    }
    try_on(ctx, s, id, active);
}

/// Shows the gallery's `id` across the app, in place of a draft.
fn try_on(ctx: &egui::Context, s: &mut PanelState, id: String, active: &str) {
    s.drop_draft();
    s.notice.clear();
    if id == active {
        preview::end(ctx);
    } else {
        preview::show(ctx, Preview::Listed(id));
    }
}

fn ask_discard(ctx: &egui::Context) {
    controls::ask(
        ctx,
        Confirm::danger(
            "theme-discard",
            texts::draft_discard_title(),
            Some(texts::draft_discard_message()),
            texts::draft_discard(),
        ),
    );
}

fn ask_open(ctx: &egui::Context, s: &mut PanelState, t: gelabber_client::Theme, new: bool) {
    if s.draft_dirty() {
        s.after_discard = Some(Box::new(Pending2::Open(Box::new(t), new)));
        ask_discard(ctx);
    } else {
        open_draft(ctx, s, t, new);
    }
}

fn open_draft(ctx: &egui::Context, s: &mut PanelState, t: gelabber_client::Theme, new: bool) {
    preview::end(ctx);
    s.baseline = (!new).then(|| t.clone());
    s.draft = Some(t);
    s.editing = Default::default();
    s.notice.clear();
}

fn can_create(doc: &ThemeDocument) -> bool {
    doc.custom_themes.len() < MAX_THEMES
}

const EYEBROW: TextStyle = text::CAPS;

fn workbench(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut PanelState,
    doc: &ThemeDocument,
    chosen: &Definition,
    selected: &str,
    blocked: bool,
) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let can_create = can_create(doc);
    let width = ui.available_width();
    let top = ui.cursor().min;
    let eyebrow = if s.draft.is_some() {
        texts::workbench_draft()
    } else {
        texts::workbench_preview()
    }
    .to_uppercase();
    Block::single(ui, &eyebrow, EYEBROW, c.muted).paint(ui.painter(), pos2(top.x, top.y + 6.85));
    let title = match &s.draft {
        Some(d) if d.name.trim().is_empty() => texts::workbench_new_theme().to_owned(),
        Some(d) => d.name.clone(),
        None if selected == SYSTEM => texts::system_title().to_owned(),
        None if selected == DESKTOP => texts::desktop_name().to_owned(),
        None => chosen.name.clone(),
    };
    ui.add_space(24.0 + 4.0);
    let w = ui.available_width();
    controls::paragraph(ui, &title, text::TITLE_SM, c.text, w);
    ui.add_space(16.0);
    if selected == SYSTEM && s.draft.is_none() {
        system_pair(ui, app, s, doc);
        ui.add_space(16.0);
    }
    let draft_def = s.draft.as_ref().and_then(definition_of);
    let shown = draft_def.clone().unwrap_or_else(|| chosen.clone());
    let prev = Rect::from_min_size(ui.cursor().min, vec2(width, 270.0));
    paint_preview(ui, prev, &shown, false, ui.clip_rect());
    ui.allocate_exact_size(vec2(width, 270.0), Sense::hover());
    let issues = theme::contrast_issues(&shown);
    if !issues.is_empty() {
        ui.add_space(16.0);
        let st = TextStyle::new(13.0, 400.0, 1.5);
        let boxed_top = ui.cursor().min;
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
            boxed_top + vec2(15.0, 13.0),
            vec2(width - 30.0, 1000.0),
        )));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let painter = ui.painter().clone();
        let backdrop = painter.add(egui::Shape::Noop);
        controls::paragraph(
            &mut child,
            texts::contrast_title(),
            st.weight(700.0),
            c.text,
            width - 30.0,
        );
        for issue in &issues {
            child.add_space(6.0);
            controls::paragraph(&mut child, issue, st, c.muted, width - 30.0);
            child.add_space(6.0);
        }
        if draft_def.as_ref().is_some_and(|d| !theme::can_save(d)) {
            child.add_space(6.0);
            controls::read_paragraph(
                &mut child,
                "theme-gradient-blocked",
                egui::Role::Label,
                texts::gradient_blocked(),
                st,
                c.muted,
                width - 30.0,
            );
            child.add_space(6.0);
        }
        if let Some(d) = &draft_def
            && child
                .add(Button::new(texts::contrast_fix()).small())
                .clicked()
        {
            let fixed = theme::fixed(d.clone());
            let mut t = stored_of(&fixed);
            if let Some(old) = &s.draft {
                t.id = old.id.clone();
                t.name = old.name.clone();
            }
            s.draft = Some(t);
            s.editing = Default::default();
        }
        let h = child.min_rect().height() + 26.0;
        let rect = Rect::from_min_size(boxed_top, vec2(width, h));
        painter.set(
            backdrop,
            egui::epaint::RectShape::new(
                rect,
                corner(theme.radius.sm),
                c.panel,
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            ),
        );
        ui.allocate_exact_size(vec2(width, h), Sense::hover());
    }
    ui.add_space(16.0);
    if s.draft.is_some() {
        editor(ui, app, s, blocked);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if ui
            .add(
                Button::new(texts::action_copy())
                    .small()
                    .disabled(!can_create || blocked),
            )
            .clicked()
        {
            let t = copy_theme(chosen);
            open_draft(&ctx, s, t, true);
        }
        if chosen.id.starts_with("custom-") && selected == chosen.id {
            if ui
                .add(Button::new(texts::action_edit()).small().disabled(blocked))
                .clicked()
            {
                open_draft(&ctx, s, stored_of(chosen), false);
            }
            if ui
                .add(
                    Button::new(common::delete())
                        .small()
                        .variant(ButtonVariant::DangerOutline)
                        .disabled(blocked),
                )
                .clicked()
            {
                s.deleting = Some(chosen.id.clone());
                controls::ask(
                    &ctx,
                    Confirm::danger(
                        "theme-delete",
                        texts::delete_title(&chosen.name),
                        None,
                        common::delete(),
                    ),
                );
            }
        }
        if ui
            .add(Button::new(texts::action_export()).small())
            .clicked()
        {
            export_theme(&ctx, &stored_of(chosen));
        }
        if ui.add(Button::new(texts::action_send()).small()).clicked() {
            s.sending = Some(SendDialog::new(stored_of(chosen)));
        }
    });
}

/// "System": the themes for the device's light and dark, saved at once.
fn system_pair(ui: &mut Ui, app: &AppCtx, s: &mut PanelState, doc: &ThemeDocument) {
    let ctx = ui.ctx().clone();
    let c = Theme::of(&ctx).c;
    let label = TextStyle::new(12.0, 400.0, 1.5);
    let half = (ui.available_width() - 10.0) / 2.0;
    let top = ui.cursor().min;
    let height = 18.0 + 6.0 + 37.0;
    let mut pair = doc.system.clone();
    let mut picked = false;
    for (i, (mode, name, id)) in [
        (Mode::Light, texts::mode_light(), &mut pair.light),
        (Mode::Dark, texts::mode_dark(), &mut pair.dark),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(
            pos2(top.x + i as f32 * (half + 10.0), top.y),
            vec2(half, height),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        controls::paint(&child, rect.min, name, label, c.text);
        child.add_space(18.0 + 6.0);
        let options: Vec<(String, String)> = presets()
            .into_iter()
            .chain(doc.custom_themes.iter().filter_map(definition_of))
            .filter(|t| t.mode == mode)
            .map(|t| (t.id, t.name))
            .collect();
        picked |= controls::select_named(&mut child, ("theme-system", i), Some(name), &options, id);
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(ui.available_width(), height)));
    if picked {
        if change(&ctx, app, Op::System(pair)) {
            s.keep_after_save = Some(common::saved());
        } else {
            s.notice.error(ui, common::not_saved());
        }
    }
    ui.add_space(6.0);
    let width = ui.available_width();
    controls::paragraph(ui, texts::system_pick_hint(), label, c.muted, width);
}

/// A 40px editor input on the panel colour (`.theme-editor input`).
pub(super) fn editor_field(
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    mono: bool,
    limit: usize,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, 40.0));
    let fid = crate::widgets::field::field_id(id);
    let focused = ui.memory(|m| m.has_focus(fid));
    crate::widgets::field_box(ui.painter(), rect, &theme, focused, false);
    let st = if mono {
        TextStyle::new(11.0, 400.0, 1.5)
    } else {
        TextStyle::new(12.0, 400.0, 1.5)
    };
    let color = c.text;
    let mut layouter = move |ui: &Ui, buf: &dyn egui::TextBuffer, _w: f32| {
        let mut format = st.format(color);
        if mono {
            format.font_id = egui::FontId::monospace(11.0);
        }
        let job = egui::text::LayoutJob::single_section(buf.as_str().to_owned(), format);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let pad = if mono { 6 } else { 9 };
    let edit = egui::TextEdit::singleline(value)
        .id(fid)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(pad, 11)))
        .desired_width(width - 2.0)
        .char_limit(limit)
        .layouter(&mut layouter);
    let inner = rect.shrink(1.0);
    let r = ui
        .scope_builder(UiBuilder::new().max_rect(inner), |ui| ui.add(edit))
        .inner;
    ui.advance_cursor_after_rect(rect);
    r
}

/// The editor's fields of the colours `shown`, two in a row.
fn color_grid(
    ui: &mut Ui,
    s: &mut PanelState,
    draft: &mut gelabber_client::Theme,
    shown: std::ops::Range<usize>,
) {
    let width = ui.available_width();
    let half = (width - 10.0) / 2.0;
    let rows = shown.len().div_ceil(2) as f32;
    let grid_top = ui.cursor().min;
    // The label, 6px, the field.
    let cell_h = 18.0 + 6.0 + color_field::HEIGHT;
    for (at, i) in shown.clone().enumerate() {
        let col = (at % 2) as f32;
        let row = (at / 2) as f32;
        let rect = Rect::from_min_size(
            pos2(
                grid_top.x + col * (half + 10.0),
                grid_top.y + row * (cell_h + 10.0),
            ),
            vec2(half, cell_h),
        );
        let label = COLOR_LABELS[i]();
        let style = TextStyle::new(12.0, 400.0, 1.5);
        controls::paint(ui, rect.min, label, style, Theme::of(ui.ctx()).c.text);
        let field = rect.with_min_y(rect.bottom() - color_field::HEIGHT);
        let mut child = ui.new_child(UiBuilder::new().max_rect(field));
        color_field::show(
            &mut child,
            &format!("theme-{i}"),
            label,
            color_slot(&mut draft.colors, i),
            &mut s.editing[i],
        );
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(
        grid_top,
        vec2(width, rows * cell_h + (rows - 1.0) * 10.0),
    ));
}

/// The switch for a gradient on `area`, and while it is on its second colour
/// and its direction.
fn gradient_fields(
    ui: &mut Ui,
    s: &mut PanelState,
    draft: &mut gelabber_client::Theme,
    area: Area,
) {
    let (label, from) = match area {
        Area::Background => (texts::gradient_background(), texts::color_background()),
        Area::Sidebar => (texts::gradient_sidebar(), texts::color_panel()),
        Area::Accent => (texts::gradient_accent(), texts::color_accent()),
    };
    let Some(def) = definition_of(draft) else {
        return;
    };
    let flat = def.is_high_contrast();
    let mut gradient = draft
        .gradients
        .as_ref()
        .and_then(|g| stored_gradient(g, area))
        .filter(|_| !flat)
        .cloned();
    let editing = COLOR_LABELS.len() + area as usize;
    let mut on = gradient.is_some();
    let hint = flat.then(texts::gradient_high_contrast);
    let id = ("theme-gradient", area as usize);
    if controls::switch_row_open(ui, id, label, hint, &mut on, flat) {
        gradient = on.then(|| {
            let first = theme::first_gradient(&def.colors, area);
            ThemeGradient {
                to: hex_of(first.to),
                angle: first.angle.degrees(),
            }
        });
        s.editing[editing] = ColorEdit::default();
        with_gradient(draft, area, gradient.clone());
    }
    let Some(mut shown) = gradient else { return };
    let before = shown.clone();
    let width = ui.available_width();
    let top = ui.cursor().min;
    let size = vec2((width - 10.0) / 2.0, 18.0 + 6.0 + color_field::HEIGHT);
    let cell = |at: f32| Rect::from_min_size(top + vec2(at * (size.x + 10.0), 0.0), size);
    let to = texts::gradient_to(from);
    let angle = texts::gradient_angle(from);
    for (rect, label) in [(cell(0.0), &to), (cell(1.0), &angle)] {
        let style = TextStyle::new(12.0, 400.0, 1.5);
        controls::paint(ui, rect.min, label, style, Theme::of(ui.ctx()).c.text);
    }
    let field = |rect: Rect| {
        UiBuilder::new().max_rect(rect.with_min_y(rect.bottom() - color_field::HEIGHT))
    };
    color_field::show(
        &mut ui.new_child(field(cell(0.0))),
        &format!("theme-{editing}"),
        &to,
        &mut shown.to,
        &mut s.editing[editing],
    );
    let options = Angle::ALL.map(|a| (a.degrees().to_string(), a.label().to_owned()));
    let mut chosen = shown.angle.to_string();
    controls::select_named(
        &mut ui.new_child(field(cell(1.0))),
        id,
        Some(&angle),
        &options,
        &mut chosen,
    );
    shown.angle = chosen.parse().unwrap_or(shown.angle);
    if shown != before {
        with_gradient(draft, area, Some(shown));
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(width, size.y)));
}

/// Five random numbers from 0 up to 1.
fn dice() -> [f64; 5] {
    let id = uuid::Uuid::new_v4();
    let b = id.as_bytes();
    // Not the bytes that hold the id's version and variant.
    [
        [b[0], b[1]],
        [b[2], b[3]],
        [b[4], b[5]],
        [b[10], b[11]],
        [b[12], b[13]],
    ]
    .map(|pair| f64::from(u16::from_be_bytes(pair)) / 65536.0)
}

fn editor(ui: &mut Ui, app: &mut AppCtx, s: &mut PanelState, blocked: bool) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let width = ui.available_width();
    let label = TextStyle::new(12.0, 400.0, 1.5);
    let Some(mut draft) = s.draft.take() else {
        return;
    };
    controls::paint(ui, ui.cursor().min, texts::editor_name(), label, c.text);
    ui.add_space(18.0 + 6.0);
    let mut name = draft.name.clone();
    if editor_field(ui, "theme-name", &mut name, false, 60).changed() {
        draft.name = name;
    }
    ui.add_space(16.0);
    let half = (width - 10.0) / 2.0;
    let top = ui.cursor().min;
    for (i, (title, options)) in [
        (
            texts::editor_mode(),
            vec![("dark", texts::mode_dark()), ("light", texts::mode_light())],
        ),
        (
            texts::editor_style(),
            vec![
                ("clear", texts::style_clear()),
                ("soft", texts::style_soft()),
                ("terminal", texts::style_terminal()),
            ],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(
            pos2(top.x + i as f32 * (half + 10.0), top.y),
            vec2(half, 70.0),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        controls::paint(&child, rect.min, title, label, c.text);
        child.add_space(18.0 + 6.0);
        let opts: Vec<(String, String)> = options
            .iter()
            .map(|(k, l)| ((*k).to_owned(), (*l).to_owned()))
            .collect();
        let value = if i == 0 {
            &mut draft.mode
        } else {
            &mut draft.style
        };
        controls::select(&mut child, ("theme-editor", i), &opts, value);
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(width, 18.0 + 6.0 + 37.0)));
    ui.add_space(16.0);
    controls::paint(
        ui,
        ui.cursor().min,
        texts::editor_colors(),
        TextStyle::new(13.0, 600.0, 1.5),
        c.text,
    );
    ui.add_space(19.5 + 10.0);
    let random = Button::new(texts::action_random()).small();
    if ui.add(random).clicked()
        && let Some(d) = definition_of(&draft)
    {
        draft = stored_of(&theme::random_colors(d, dice()));
        s.editing = Default::default();
    }
    ui.add_space(10.0);
    color_grid(ui, s, &mut draft, 0..OWN_SIDEBARS);
    ui.add_space(4.0);
    let mut own = draft.colors.sidebar_text.is_some();
    if controls::switch_row_open(
        ui,
        "theme-sidebars",
        texts::editor_sidebars(),
        None,
        &mut own,
        false,
    ) {
        with_own_sidebars(&mut draft, own);
        s.editing = Default::default();
    }
    if own {
        color_grid(ui, s, &mut draft, OWN_SIDEBARS..COLOR_LABELS.len());
    }
    for area in Area::ALL {
        gradient_fields(ui, s, &mut draft, area);
    }
    ui.add_space(16.0);
    let mut save = false;
    let mut cancel = false;
    let mut shown = preview::shows_draft(&ctx);
    let unnamed = draft.name.trim().is_empty();
    let unreadable = definition_of(&draft).is_some_and(|d| !theme::can_save(&d));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        save = ui
            .add(
                Button::new(texts::editor_save())
                    .primary()
                    .disabled(blocked || unnamed || unreadable),
            )
            .clicked();
        let try_on = Button::new(texts::action_try_on()).disabled(shown);
        shown |= ui.add(try_on).clicked();
        let send = Button::new(texts::action_send()).disabled(unnamed);
        if ui.add(send).clicked() {
            let mut t = draft.clone();
            t.name = t.name.trim().to_owned();
            s.sending = Some(SendDialog::new(t));
        }
        cancel = ui.add(Button::new(common::cancel()).ghost()).clicked();
    });
    let dirty_now = match &s.baseline {
        Some(b) => *b != draft,
        None => true,
    };
    if save && save_theme(&ctx, app, draft.clone()) {
        preview::end(&ctx);
        s.baseline = None;
        s.keep_after_save = Some(texts::notice_saved());
        return;
    }
    if cancel {
        if dirty_now {
            s.draft = Some(draft);
            s.after_discard = Some(Box::new(Pending2::Close));
            ask_discard(&ctx);
        } else {
            s.baseline = None;
            preview::end_draft(&ctx);
        }
        return;
    }
    // The app follows the edits.
    let now = Preview::Draft(Box::new(draft.clone()));
    if shown && preview::current(&ctx).as_ref() != Some(&now) {
        preview::show(&ctx, now);
    }
    s.draft = Some(draft);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testkit::{click_last, click_role};

    #[test]
    fn presets_round_trip_and_ops() {
        let all = presets();
        assert_eq!(all.len(), 17);
        for d in &all {
            assert_eq!(definition_of(&stored_of(d)).as_ref(), Some(d));
        }
        let doc = ThemeDocument::default();
        let custom = copy_theme(&preset("nord"));
        assert!(custom.name.ends_with(" – Eigene"));
        let save = |keep_active| Op::Save {
            theme: Box::new(custom.clone()),
            keep_active,
        };
        assert_eq!(apply_op(&doc, &save(true)).unwrap().active, "dark");
        let saved = apply_op(&doc, &save(false)).unwrap();
        assert_eq!(saved.active, custom.id);
        let deleted = apply_op(&saved, &Op::Delete(custom.id.clone())).unwrap();
        assert_eq!(deleted.active, "dark");
        assert!(apply_op(&doc, &Op::Apply("nope".into())).is_err());
    }

    /// The Gelabber presets are named in the interface's language, and so
    /// is a copy of one; the other presets keep their proper names.
    #[test]
    fn the_gelabber_presets_speak_the_interface_language() {
        use gelabber_i18n::{Locale, on_this_thread};
        let doc = ThemeDocument::default();
        for (locale, dark, light, copy) in [
            (
                Locale::De,
                "Gelabber Dunkel",
                "Gelabber Hell",
                "Gelabber Dunkel – Eigene",
            ),
            (
                Locale::En,
                "Gelabber Dark",
                "Gelabber Light",
                "Gelabber Dark – Custom",
            ),
        ] {
            let _locale = on_this_thread(locale);
            assert_eq!(preset("dark").name, dark);
            assert_eq!(preset("light").name, light);
            assert_eq!(theme_name(&doc, "dark"), dark);
            assert_eq!(theme_name(&doc, "light"), light);
            assert_eq!(theme_name(&doc, "custom-gone"), dark);
            assert_eq!(copy_theme(&preset("dark")).name, copy);
            assert_eq!(preset("nord").name, "Nord");
        }
    }

    /// Both ways to copy the chosen theme, in the toolbar and under the
    /// theme, say the same, and the copy is named in English.
    #[test]
    fn both_ways_to_copy_a_theme_say_the_same() {
        use crate::app::testkit::{FakeApi, english_account, launcher, wait_for, workspace};
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-copy-label");
        let api = FakeApi::start(true, |method, path, _| {
            english_account(method, path).or_else(|| workspace(method, path))
        });
        let mut harness = launcher(&api, "/settings/themes");
        let copies = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_role_and_label(Role::Button, "Copy as custom theme")
                .count()
        };
        wait_for(&mut harness, "both buttons", |h| copies(h) == 2);
        for old in ["+ Custom theme", "Use as template"] {
            assert!(harness.query_by_label(old).is_none(), "{old}");
        }
        // The toolbar's, the first.
        crate::app::testkit::click_node(&mut harness, "Copy as custom theme", |h| {
            h.query_all_by_role_and_label(Role::Button, "Copy as custom theme")
                .next()
                .map(crate::app::testkit::id_of)
        });
        wait_for(&mut harness, "the draft", |h| {
            super::super::page_state(&h.ctx)
                .lock()
                .themes
                .draft
                .is_some()
        });
        let draft = super::super::page_state(&harness.ctx)
            .lock()
            .themes
            .draft
            .clone()
            .expect("draft");
        assert_eq!(draft.name, "Gelabber Dark – Custom");
    }

    /// A theme change the server refuses, then a document it cannot read
    /// (theme/account.ts): the sync box says so and offers the retry.
    #[test]
    fn failed_theme_saves_and_unknown_documents() {
        use crate::app::testkit::{FakeApi, Reply, launcher, wait_for_label};
        use egui::accesskit::Role;

        let _config = crate::platform::paths::testing::TempConfig::new("themes-failed");
        let garbage = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let serve = garbage.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("PUT", "/me/themes/v2") => Some(Reply::error(500, "internal")),
            ("GET", "/me/themes/v2") if serve.load(std::sync::atomic::Ordering::SeqCst) => {
                Some(Reply::json(serde_json::json!({"active": 7})))
            }
            _ => None,
        });
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Hell");
        // Once the account's document is loaded (the click waits for it),
        // one click on the card applies the theme.
        click_role(&mut harness, Role::RadioButton, "Hell");
        crate::app::testkit::wait_for(&mut harness, "the light theme", |h| {
            !Theme::of(&h.ctx).is_dark()
        });
        let unsynced = "Noch nicht synchronisiert. Deine Änderung ist hier gespeichert.";
        wait_for_label(&mut harness, "Nicht gespeichert – erneut versuchen");
        // The Themes area holds the sync box with the account's state.
        harness
            .state_mut()
            .app()
            .expect("the app")
            .navigate("/settings/themes");
        wait_for_label(&mut harness, unsynced);
        // The local change shows meanwhile, as in the web.
        assert!(!Theme::of(&harness.ctx).is_dark());
        garbage.store(true, std::sync::atomic::Ordering::SeqCst);
        click_role(&mut harness, Role::Button, "Erneut anwenden");
        wait_for_label(&mut harness, "Unbekanntes Theme-Format vom Server.");
        // An operation that cannot apply says why, or the generic line.
        let doc = ThemeDocument::default();
        assert_eq!(
            apply_op(&doc, &Op::Apply("nope".into())).unwrap_err(),
            "Das ausgewählte Theme ist nicht mehr verfügbar."
        );
    }

    /// Themes that did not load with the workspace: the Themes area says so,
    /// and "Erneut versuchen" loads them.
    #[test]
    fn themes_that_failed_to_load_can_be_loaded_again() {
        use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        use std::sync::atomic::{AtomicBool, Ordering};
        let _config = crate::platform::paths::testing::TempConfig::new("themes-unloaded");
        let up = std::sync::Arc::new(AtomicBool::new(false));
        let serve = up.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/me/themes/v2") if !serve.load(Ordering::SeqCst) => {
                Some(Reply::error(503, "unavailable"))
            }
            _ => None,
        });
        let mut harness = launcher(&api, "/settings/themes");
        wait_for_label(&mut harness, texts::error_load_failed());
        up.store(true, Ordering::SeqCst);
        // While the error shows: the app's own recovery of the workspace
        // would load the themes too, once the server answers again.
        crate::app::testkit::click_role_now(&mut harness, Role::Button, "Erneut versuchen");
        // The reloaded document is the account's now.
        wait_for(&mut harness, "the themes", |h| {
            sync(&h.ctx).lock().local.is_some()
        });
        harness.run_steps(2);
        assert!(harness.query_by_label(texts::error_load_failed()).is_none());
    }

    /// Darstellung says the themes did not load, and loads them again.
    #[test]
    fn darstellung_offers_to_load_the_themes_again() {
        use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        use std::sync::atomic::{AtomicBool, Ordering};
        let _config = crate::platform::paths::testing::TempConfig::new("themes-unloaded-mode");
        let up = std::sync::Arc::new(AtomicBool::new(false));
        let serve = up.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/me/themes/v2") if !serve.load(Ordering::SeqCst) => {
                Some(Reply::error(503, "unavailable"))
            }
            _ => None,
        });
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Erneut versuchen");
        up.store(true, Ordering::SeqCst);
        // While the error shows: the app's own recovery of the workspace
        // would load the themes too, once the server answers again.
        crate::app::testkit::click_role_now(&mut harness, Role::Button, "Erneut versuchen");
        wait_for(&mut harness, "the themes", |h| {
            sync(&h.ctx).lock().local.is_some()
        });
        harness.run_steps(2);
        assert!(harness.query_by_label("Erneut versuchen").is_none());
    }

    /// Another account (a new store epoch) does not inherit the last one's
    /// local document, save or error; the window's theme stays meanwhile.
    #[test]
    fn theme_sync_belongs_to_one_account() {
        let mut s = Sync {
            local: Some(ThemeDocument::default()),
            saving: true,
            error: Some("x".into()),
            shown: Some((preset("light"), theme::Saturation::Full)),
            ..Sync::default()
        };
        s.follow_account(1);
        assert!(s.saving && s.local.is_some(), "the first account keeps it");
        s.follow_account(1);
        assert!(s.saving);
        s.follow_account(2);
        assert!(!s.saving && s.local.is_none() && s.error.is_none());
        assert_eq!(s.shown.unwrap().0, preset("light"));
        assert_eq!(s.epoch, Some(2));
    }

    /// "System" follows the OS while the app runs, as prefers-color-scheme.
    #[test]
    fn system_follows_the_os_live() {
        // apply_theme stores the theme for the next start: not in the real config.
        let _config = crate::platform::paths::testing::TempConfig::new("themes-system");
        let ctx = egui::Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        sync(&ctx).lock().local = Some(ThemeDocument {
            active: "system".into(),
            ..ThemeDocument::default()
        });
        let frame = |system: egui::Theme| {
            let input = egui::RawInput {
                system_theme: Some(system),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| apply_theme(ui.ctx(), &client, None));
            out.textures_delta.clear();
            Theme::of(&ctx).is_dark()
        };
        assert!(!frame(egui::Theme::Light));
        assert!(frame(egui::Theme::Dark));
        assert!(!frame(egui::Theme::Light));
        // Linux: the portal's preference, where winit reports none.
        crate::theme::set_os_dark(&ctx, true);
        assert!(frame(egui::Theme::Light));
    }

    /// A theme tried on shows on every page without being asked for again,
    /// is never kept for the next start, and goes with the account.
    #[test]
    fn a_theme_tried_on_is_only_shown() {
        let _config = crate::platform::paths::testing::TempConfig::new("themes-try-on");
        let ctx = egui::Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        sync(&ctx).lock().local = Some(ThemeDocument::default());
        let dark = || {
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    apply_theme(ui.ctx(), &client, None)
                });
                out.textures_delta.clear();
            }
            Theme::of(&ctx).is_dark()
        };
        let stored = || super::super::prefs::get(&ctx).theme.clone();
        assert!(dark());
        let before = stored();
        try_on_file(&ctx, copy_theme(&preset("light")));
        assert!(!dark());
        assert_eq!(stored(), before);
        preview::show(&ctx, Preview::Listed("flexoki-light".into()));
        assert!(!dark());
        assert_eq!(stored(), before);
        // Signed out, or another account.
        forget(&ctx);
        sync(&ctx).lock().local = Some(ThemeDocument::default());
        assert!(dark());
    }

    /// "System" shows the theme picked for the device's mode, the presets
    /// and own themes of that mode alone; a deleted one falls back.
    #[test]
    fn system_shows_the_chosen_pair() {
        let _config = crate::platform::paths::testing::TempConfig::new("themes-pair");
        let ctx = egui::Context::default();
        let custom = copy_theme(&preset("light-dark-sidebars"));
        let save = Op::Save {
            theme: Box::new(custom.clone()),
            keep_active: false,
        };
        let doc = apply_op(&ThemeDocument::default(), &save).unwrap();
        let pair = |light: &str, dark: &str| {
            Op::System(SystemPair {
                light: light.into(),
                dark: dark.into(),
            })
        };
        assert!(apply_op(&doc, &pair("nord", "dark")).is_err());
        assert!(apply_op(&doc, &pair("light", "missing")).is_err());
        let doc = apply_op(&doc, &pair(&custom.id, "nord")).unwrap();
        crate::theme::set_os_dark(&ctx, true);
        assert_eq!(resolve(&ctx, &doc, "system"), preset("nord"));
        crate::theme::set_os_dark(&ctx, false);
        assert_eq!(resolve(&ctx, &doc, "system").id, custom.id);
        let doc = apply_op(&doc, &Op::Delete(custom.id)).unwrap();
        assert_eq!(doc.system.light, "light");
        assert_eq!(doc.system.dark, "nord");
    }

    /// GEL-248: the device's saturation fades the theme on the window, not
    /// the one kept for the next start.
    #[test]
    fn the_theme_shows_at_the_devices_saturation() {
        use crate::theme::Saturation;
        let _config = crate::platform::paths::testing::TempConfig::new("themes-saturation");
        let ctx = egui::Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        sync(&ctx).lock().local = Some(ThemeDocument::default());
        let accent = || {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                apply_theme(ui.ctx(), &client, None);
            });
            out.textures_delta.clear();
            Theme::of(&ctx).c.accent
        };
        let full = preset("dark").colors.accent;
        assert_eq!(accent(), full);
        super::super::prefs::update(&ctx, |p| p.saturation = Saturation::None);
        let grey = accent();
        assert!(grey.r() == grey.g() && grey.g() == grey.b(), "{grey:?}");
        let kept = super::super::prefs::get(&ctx).theme.clone();
        assert_eq!(kept, Some(stored_of(&preset("dark"))));
        super::super::prefs::update(&ctx, |p| p.saturation = Saturation::Full);
        assert_eq!(accent(), full);
    }

    /// GEL-248: the hint shows while the system asks for more contrast than
    /// the theme has, "Not now" keeps it away until the system asks anew,
    /// and only its button switches.
    #[test]
    fn the_high_contrast_hint_offers_and_never_switches_by_itself() {
        use crate::app::testkit::{FakeApi, launcher, wait_for};
        use crate::platform::contrast;
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-contrast");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/settings/themes");
        harness.set_size(vec2(1280.0, 1600.0));
        type Window<'a> = egui_kittest::Harness<'a, crate::setup::Launcher>;
        let hinted = |h: &Window<'_>| h.query_by_label(texts::contrast_hint_text()).is_some();
        let dismissed = |h: &Window<'_>| super::super::prefs::get(&h.ctx).contrast_hint_dismissed;
        wait_for(&mut harness, "the area", |h| {
            h.query_all_by_label(texts::action_copy()).next().is_some()
        });
        assert!(!hinted(&harness));
        contrast::set_system(&harness.ctx, Some(true));
        wait_for(&mut harness, "the hint", hinted);
        click_role(&mut harness, Role::Button, texts::contrast_hint_dismiss());
        wait_for(&mut harness, "no hint", |h| !hinted(h) && dismissed(h));
        // Off and on again.
        contrast::set_system(&harness.ctx, Some(false));
        assert!(!dismissed(&harness));
        contrast::set_system(&harness.ctx, Some(true));
        wait_for(&mut harness, "the hint again", hinted);

        super::super::prefs::update(&harness.ctx, |p| p.device_theme = Some("nord".into()));
        wait_for(&mut harness, "Nord", |h| {
            Theme::of(&h.ctx).definition.id == "nord"
        });
        let label = texts::contrast_hint_use(texts::preset_high_contrast_dark());
        click_role(&mut harness, Role::Button, &label);
        wait_for(&mut harness, "the high-contrast theme", |h| {
            Theme::of(&h.ctx).definition.id == "high-contrast-dark" && !hinted(h)
        });
    }

    /// GEL-229: the editor adds a gradient with its colour and direction. One
    /// nobody can read text on is not saved until "Improve contrast".
    #[test]
    fn a_gradient_is_saved_once_it_is_readable() {
        use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label};
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-gradient");
        let saved = Arc::new(Mutex::new(None::<ThemeDocument>));
        let store = saved.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if (method, path) == ("PUT", "/me/themes/v2") {
                let doc: ThemeDocument = serde_json::from_str(body).expect("a document");
                *store.lock() = Some(doc.clone());
                return Some(Reply::json(serde_json::to_value(doc).unwrap()));
            }
            crate::app::testkit::english_account(method, path)
        });
        let mut h = launcher(&api, "/settings/themes");
        h.set_size(vec2(1280.0, 2400.0));
        type Window<'a> = egui_kittest::Harness<'a, crate::setup::Launcher>;
        let draft = |h: &Window<'_>| super::super::page_state(&h.ctx).lock().themes.draft.clone();
        wait_for(&mut h, "the area", |h| {
            h.query_all_by_label(texts::action_copy()).next().is_some()
        });
        click_last(&mut h, Role::Button, texts::action_copy());
        wait_for(&mut h, "the draft", |h| draft(h).is_some());
        click_last(&mut h, Role::Switch, texts::gradient_background());
        wait_for(&mut h, "the gradient", |h| {
            draft(h).is_some_and(|t| t.version == 2 && t.gradients.is_some())
        });
        wait_for_label(&mut h, &texts::color_hex_label("Background: second colour"));

        let mut unreadable = draft(&h).unwrap();
        let white = ThemeGradient {
            to: "#ffffff".into(),
            angle: 90,
        };
        with_gradient(&mut unreadable, Area::Background, Some(white));
        super::super::page_state(&h.ctx).lock().themes.draft = Some(unreadable);
        wait_for_label(&mut h, texts::gradient_blocked());
        let save = h.get_by_role_and_label(Role::Button, texts::editor_save());
        assert!(save.accesskit_node().is_disabled());
        click_role(&mut h, Role::Button, texts::contrast_fix());
        wait_for(&mut h, "a readable draft", |h| {
            h.query_by_label(texts::gradient_blocked()).is_none()
        });
        click_role(&mut h, Role::Button, texts::editor_save());
        wait_for(&mut h, "the saved theme", |_| saved.lock().is_some());
        let theme = saved.lock().clone().unwrap().custom_themes.remove(0);
        let gradient = theme.gradients.clone().unwrap().background.unwrap();
        assert_eq!(gradient.angle, 90);
        assert_ne!(gradient.to, "#ffffff");
        assert!(theme::can_save(&definition_of(&theme).unwrap()));
    }

    /// The desktop's colours are a theme of their own: its palette first
    /// (Omarchy's theme as the preset of its name where Gelabber has one),
    /// then light or dark with its accent; none where it has neither. The
    /// other themes, "System" too, ignore them.
    #[test]
    fn the_desktop_has_its_own_entry() {
        let ctx = egui::Context::default();
        crate::theme::set_os_dark(&ctx, true);
        assert_eq!(desktop_theme(&ctx), None);
        let doc = ThemeDocument::default();
        assert_eq!(resolve(&ctx, &doc, "desktop"), preset("dark"));

        let accent = Color32::from_rgb(53, 132, 228);
        crate::theme::set_os_accent(&ctx, Some(accent));
        let (d, source) = desktop_theme(&ctx).unwrap();
        assert_eq!(source, DesktopSource::Accent);
        assert_eq!(d.colors.accent, accent);
        assert_eq!(d.colors.background, preset("dark").colors.background);

        let derived = Definition {
            id: "system".into(),
            name: "Hackerman".into(), // i18n-ok
            ..Definition::light()
        };
        let omarchy = |slug: &str| {
            crate::theme::set_desktop_palette(
                &ctx,
                Some(crate::theme::DesktopPalette::Omarchy {
                    slug: slug.into(),
                    colors: derived.clone(),
                }),
            );
            desktop_theme(&ctx).unwrap()
        };
        let nord = DesktopSource::Omarchy("Nord".into());
        assert_eq!(omarchy("nord"), (preset("nord"), nord));
        assert_eq!(resolve(&ctx, &doc, "desktop"), preset("nord"));
        assert_eq!(resolve(&ctx, &doc, "system"), preset("dark"));
        assert_eq!(resolve(&ctx, &doc, "gruvbox"), preset("gruvbox"));
        // Contrast fixed as the presets are.
        let fixed = crate::theme::fixed(derived.clone());
        let hackerman = DesktopSource::Omarchy("Hackerman".into());
        assert_eq!(omarchy("hackerman"), (fixed.clone(), hackerman));
        // Not Gelabber's own presets: those are no Omarchy theme.
        assert_eq!(omarchy("light").0, fixed);

        crate::theme::set_desktop_palette(
            &ctx,
            Some(crate::theme::DesktopPalette::Kde(derived.clone())),
        );
        assert_eq!(desktop_theme(&ctx), Some((fixed, DesktopSource::Kde)));
    }

    /// The theme of this device wins over the account's until it is
    /// switched off, and a theme the account no longer has does not.
    #[test]
    fn the_devices_own_theme_wins() {
        let _config = crate::platform::paths::testing::TempConfig::new("themes-device");
        let ctx = egui::Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        sync(&ctx).lock().local = Some(ThemeDocument::default());
        let shown = || {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                apply_theme(ui.ctx(), &client, None);
            });
            out.textures_delta.clear();
            Theme::of(&ctx).definition.id.clone()
        };
        assert_eq!(shown(), "dark");
        set_own_theme(&ctx, Some("light-dark-sidebars".into()));
        assert_eq!(shown(), "light-dark-sidebars");
        set_own_theme(&ctx, Some("custom-gone".into()));
        assert_eq!(shown(), "dark");
        set_own_theme(&ctx, None);
        assert_eq!(shown(), "dark");
    }

    /// In a server its accent colour replaces that of the account's theme
    /// (GEL-232), and nothing else of it: not in direct messages or in the
    /// server's settings, not once the account switched it off, and the next
    /// start opens with the account's own.
    #[test]
    fn a_servers_accent_shows_in_the_server_alone() {
        use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_for, workspace};
        use egui::accesskit::Role;
        let _config = crate::platform::paths::testing::TempConfig::new("themes-server-accent");
        let saved = Arc::new(Mutex::new(ThemeDocument {
            revision: 1,
            active: "nord".into(),
            ..ThemeDocument::default()
        }));
        let store = saved.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            if path == "/me/themes/v2" {
                let mut doc = store.lock();
                if method == "PUT" {
                    *doc = serde_json::from_str(body).expect("a document");
                    doc.revision += 1;
                }
                return Some(Reply::json(serde_json::to_value(&*doc).unwrap()));
            }
            let mut reply = workspace(method, path)?;
            if path == "/servers" {
                reply.body[0]["accent"] = "#3aa89f".into();
            } else if path == format!("/servers/{HOME}") {
                reply.body["accent"] = "#3aa89f".into();
            }
            Some(reply)
        });
        let channel = format!("/s/{HOME}/c/{ALLGEMEIN}");
        let mut h = launcher(&api, &channel);
        h.set_size(vec2(1280.0, 1600.0));
        let go = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>, path: &str| {
            h.state_mut().app().expect("signed in").navigate(path);
        };
        let shows = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>, wanted: Color32| {
            wait_for(h, &format!("{wanted:?}"), |h| {
                Theme::of(&h.ctx).c.accent == wanted
            });
        };
        let own = preset("nord").colors;
        let teal = Color32::from_rgb(0x3a, 0xa8, 0x9f);
        shows(&mut h, teal);
        let drawn = Theme::of(&h.ctx).definition.colors;
        assert_eq!(
            drawn,
            theme::BaseColors {
                accent: teal,
                ..own
            }
        );
        let next_start = super::super::prefs::get(&h.ctx).theme;
        assert_eq!(next_start, Some(stored_of(&preset("nord"))));

        go(&mut h, "/dms");
        shows(&mut h, own.accent);
        go(&mut h, &channel);
        shows(&mut h, teal);
        go(&mut h, &format!("/s/{HOME}/settings"));
        shows(&mut h, own.accent);

        go(&mut h, "/settings/themes");
        click_last(&mut h, Role::Switch, texts::server_accents_label());
        wait_for(&mut h, "the switch", |_| !saved.lock().use_server_accents);
        go(&mut h, &channel);
        crate::app::testkit::wait_until_idle(&mut h);
        assert_eq!(Theme::of(&h.ctx).c.accent, own.accent);
    }

    /// Whatever a server suggests, what is written on it reads at 4.5:1, in
    /// every preset, and so does text in its colour.
    #[test]
    fn a_servers_accent_is_made_readable() {
        for own in presets() {
            for red in (0..=255).step_by(5) {
                let mut d = own.clone();
                d.colors.accent = Color32::from_rgb(red, 119, 119);
                let c = Theme::from_definition(d).c;
                let on_accent = theme::contrast(c.accent_ink, c.accent);
                assert!(on_accent >= 4.5, "{} {red}: {on_accent}", own.id);
                let as_text = theme::contrast(c.accent_text, c.bg);
                assert!(as_text >= 4.5, "{} {red}: {as_text}", own.id);
            }
        }
    }

    /// Another device's change (the client read a newer document) shows at
    /// once, but not over a change that is still to be saved here.
    #[test]
    fn a_newer_document_replaces_the_local_one() {
        let doc = |active: &str, revision| ThemeDocument {
            active: active.into(),
            revision,
            ..ThemeDocument::default()
        };
        let account = doc("gruvbox", 5);
        let mut s = Sync {
            local: Some(doc("nord", 4)),
            ..Sync::default()
        };
        assert_eq!(newest(Some(&account), &s).unwrap().active, "gruvbox");
        s.pending = Some(Op::Apply("nord".into()));
        assert_eq!(newest(Some(&account), &s).unwrap().active, "nord");
    }

    /// The pickers of "System", the switch for this device and the
    /// sidebars' colours in the editor, each used once.
    #[test]
    fn the_themes_area_offers_the_pair_the_device_and_the_sidebars() {
        use crate::app::testkit::{FakeApi, Reply, launcher, wait_for};
        use egui::accesskit::Role;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-area");
        let saved = Arc::new(Mutex::new(ThemeDocument {
            revision: 1,
            active: "system".into(),
            ..ThemeDocument::default()
        }));
        let store = saved.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            let mut doc = store.lock();
            match (method, path) {
                ("PUT", "/me/themes/v2") => {
                    *doc = serde_json::from_str(body).expect("a document");
                    doc.revision += 1;
                }
                ("GET", "/me/themes/v2") => {}
                _ => return None,
            }
            Some(Reply::json(serde_json::to_value(&*doc).unwrap()))
        });
        let mut harness = launcher(&api, "/settings/themes");
        harness.set_size(vec2(1280.0, 1600.0));
        click_role(&mut harness, Role::ComboBox, "Hell");
        click_role(&mut harness, Role::ListBoxOption, "Flexoki Light");
        wait_for(&mut harness, "the pair", |_| {
            saved.lock().system.light == "flexoki-light"
        });

        click_last(&mut harness, Role::Switch, texts::device_label());
        let own = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            super::super::prefs::get(&h.ctx).device_theme.clone()
        };
        wait_for(&mut harness, "the switch", |h| {
            own(h).as_deref() == Some("system")
        });
        assert_eq!(saved.lock().active, "system");

        let draft = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            super::super::page_state(&h.ctx).lock().themes.draft.clone()
        };
        crate::app::testkit::click_node(&mut harness, texts::action_copy(), |h| {
            use egui_kittest::kittest::Queryable;
            h.query_all_by_role_and_label(Role::Button, texts::action_copy())
                .next()
                .map(crate::app::testkit::id_of)
        });
        wait_for(&mut harness, "the draft", |h| draft(h).is_some());
        click_last(&mut harness, Role::Switch, texts::editor_sidebars());
        wait_for(&mut harness, "the sidebars' colours", |h| {
            draft(h).is_some_and(|t| t.version == 2 && t.colors.sidebar_text.is_some())
        });
    }

    /// GEL-840: "delete?" deletes the theme it names, also when another
    /// device chose another one before the answer.
    #[test]
    fn the_theme_named_in_the_question_is_deleted() {
        use crate::app::testkit::{FakeApi, Reply, launcher, wait_for_label, wait_until};
        use egui::accesskit::Role;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-delete-named");
        let custom = |name: &str| gelabber_client::Theme {
            name: name.into(),
            ..copy_theme(&preset("nord"))
        };
        let (named, other) = (custom("Abend"), custom("Morgen"));
        let saved = Arc::new(Mutex::new(ThemeDocument {
            revision: 1,
            active: named.id.clone(),
            custom_themes: vec![named, other.clone()],
            ..ThemeDocument::default()
        }));
        let store = saved.clone();
        let api = FakeApi::with_gateway(true, move |method, path, body| {
            let mut doc = store.lock();
            match (method, path) {
                ("PUT", "/me/themes/v2") => {
                    *doc = serde_json::from_str(body).expect("a document");
                    doc.revision += 1;
                }
                ("GET", "/me/themes/v2") => {}
                _ => return crate::app::testkit::workspace(method, path),
            }
            Some(Reply::json(serde_json::to_value(&*doc).unwrap()))
        });
        let mut harness = launcher(&api, "/settings/themes");
        harness.set_size(vec2(1280.0, 1600.0));
        click_role(&mut harness, Role::Button, "Löschen");
        wait_for_label(&mut harness, "Theme „Abend“ löschen?");

        {
            let mut doc = saved.lock();
            doc.active = other.id.clone();
            doc.revision = 2;
        }
        api.gateway.push(serde_json::json!({"op": "th", "n": 2}));
        wait_until(&mut harness, "the other device's choice", |h| {
            let app = h.state_mut().app().expect("the app");
            app.client()
                .with_state(|s| s.themes.as_ref().is_some_and(|t| t.active == other.id))
        });
        harness.run_steps(2);
        click_last(&mut harness, Role::Button, "Löschen");
        wait_until(&mut harness, "the deletion", |_| {
            saved.lock().custom_themes.len() == 1
        });
        let doc = saved.lock();
        assert_eq!(doc.custom_themes[0].name, "Morgen");
        assert_eq!(doc.active, other.id);
    }

    #[test]
    fn import_is_strict() {
        let t = stored_of(&preset("nord"));
        let json = serde_json::to_vec(&t).unwrap();
        let imported = import_theme(&json).unwrap();
        assert!(imported.id.starts_with("custom-"));
        // Sidebar colours come in version 2, both or neither.
        let own = stored_of(&preset("light-dark-sidebars"));
        assert_eq!((t.version, own.version), (1, 2));
        let import = |t: &gelabber_client::Theme| import_theme(&serde_json::to_vec(t).unwrap());
        assert_eq!(import(&own).unwrap().colors, own.colors);
        let mut old = own.clone();
        old.version = 1;
        assert!(import(&old).is_err());
        let mut half = own;
        half.colors.sidebar_muted = None;
        assert!(import(&half).is_err());
        // Gradients too, at least one, with a colour and a fixed angle.
        let nord = serde_json::to_value(&t).unwrap();
        let import = |version: u8, gradients: serde_json::Value| {
            let mut file = nord.clone();
            file["version"] = version.into();
            file["gradients"] = gradients;
            import_theme(file.to_string().as_bytes())
        };
        let accent = |g: serde_json::Value| serde_json::json!({ "accent": g });
        let good = accent(serde_json::json!({"to": "#b48ead", "angle": 90}));
        let mut imported = import(2, good.clone()).unwrap();
        assert_eq!(serde_json::to_value(&imported.gradients).unwrap(), good);
        assert_eq!(
            stored_of(&definition_of(&imported).unwrap()),
            imported.clone()
        );
        with_gradient(&mut imported, Area::Accent, None);
        assert_eq!((imported.version, imported.gradients), (1, None));
        assert!(import(1, good).is_err());
        for bad in [
            serde_json::json!({}),
            serde_json::json!({"rail": {"to": "#b48ead", "angle": 90}}),
            accent(serde_json::json!({"to": "red", "angle": 90})),
            accent(serde_json::json!({"to": "#b48ead", "angle": 60})),
            accent(serde_json::json!({"to": "#b48ead"})),
            accent(serde_json::json!({"to": "#b48ead", "angle": 0, "x": 1})),
        ] {
            assert!(import(2, bad.clone()).is_err(), "{bad}");
        }
        assert!(import_theme(b"{").is_err());
        assert!(import_theme(br#"{"version":1}"#).is_err());
    }
}
