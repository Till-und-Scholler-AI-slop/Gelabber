//! Themes: the built-in palettes (theme/presets.ts), the account's theme
//! document (`/me/themes/v2`, theme/account.ts), this device's own theme
//! (theme/device.ts) and which theme the window shows, with import and
//! export. What the settings show of them: the choice on Darstellung
//! (choice.rs), all of them (gallery.rs) and the editor of an own one
//! (editor.rs).

use std::sync::Arc;

use egui::{Color32, Id};
use gelabber_client::{
    ApiError, Client, SystemPair, ThemeColors, ThemeDocument, ThemeGradient, ThemeGradients,
};
use gelabber_i18n::themes as texts;
use parking_lot::Mutex;
use uuid::Uuid;

mod choice;
mod editor;
mod excerpt;
mod gallery;
mod preview;
mod send;

pub(super) use choice::{Choice, choice, device_rows, wanted_more_contrast};
pub(super) use editor::{editor, leave as leave_editor};
pub(crate) use excerpt::{FACE_TEXT_H, face as paint_face};
pub(super) use gallery::{PanelState, area};
use preview::Preview;
pub(crate) use preview::{escape as escape_preview, keep_file, shows_draft, try_on_file};
use send::Sent;

use super::op_pending;
use crate::app::AppCtx;
use crate::gradient::{Angle, Area, Gradient, Gradients};
use crate::task::{Pending, poll};
use crate::theme::{self, BaseColors, Definition, Mode, SidebarInk, Style, Theme, hex};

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

/// A theme chosen in the settings shows, whatever was tried on: also the one
/// in use already.
fn pick_theme(ctx: &egui::Context, app: &AppCtx, doc: &ThemeDocument, id: &str) {
    preview::end(ctx);
    if active(ctx, doc) != id {
        choose_theme(ctx, app, doc, id);
    }
}

/// What this device shows, as the id of a theme: its own, else the account's.
fn active(ctx: &egui::Context, doc: &ThemeDocument) -> String {
    own_theme(ctx, doc).unwrap_or_else(|| doc.active.clone())
}

/// Puts `theme` in the pair as the one for its mode.
fn into_pair(pair: &mut SystemPair, theme: &Definition) {
    match theme.mode {
        Mode::Light => pair.light = theme.id.clone(),
        Mode::Dark => pair.dark = theme.id.clone(),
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
    if matches!(op, Op::Apply(_) | Op::Save { .. }) {
        // The account's light and its dark theme are the last ones chosen:
        // from light to dark and back leads to the same one, and "System"
        // takes them.
        for id in [&doc.active, &next.active] {
            if let Some(theme) = find(&next, id) {
                into_pair(&mut next.system, &theme);
            }
        }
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
            s.error = Some(e);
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
    let mut accent = None;
    let wanted = match (&s.preview, doc.zip(active)) {
        (Some(Preview::File(t) | Preview::Draft(t)), _) => definition_of(t),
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
        drop(s);
        theme::step(ctx);
        return;
    }
    // Another theme fades in; an edited one and a server's accent colour
    // show at once.
    let other = s.shown.as_ref().is_some_and(|(d, _)| d.id != shown.0.id);
    s.shown = Some(shown.clone());
    let preview = s.preview.is_some();
    drop(s);
    let shown = Theme::shown(shown.0, shown.1);
    if other {
        theme::fade_to(ctx, shown);
    } else {
        theme::set(ctx, shown);
    }
    // The first paint of the next start uses it (never a preview, nor a
    // server's accent).
    if !preview {
        let stored = stored_of(&wanted);
        if super::prefs::get(ctx).theme.as_ref() != Some(&stored) {
            super::prefs::update(ctx, |p| p.theme = Some(stored));
        }
    }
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
    crate::platform::files::save(ctx, texts::action_export_title(), &name, bytes);
}

fn can_create(doc: &ThemeDocument) -> bool {
    doc.custom_themes.len() < MAX_THEMES
}

#[cfg(test)]
pub(crate) mod tests {
    use egui::vec2;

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

    type Window<'a> = egui_kittest::Harness<'a, crate::setup::Launcher>;

    /// The theme in the editor.
    fn draft(h: &Window<'_>) -> Option<gelabber_client::Theme> {
        let state = super::super::page_state(&h.ctx);
        let state = state.lock();
        state.themes.edits.as_ref().map(|e| e.theme.clone())
    }

    /// An account whose theme document is kept, and shared with the test.
    fn account(doc: ThemeDocument) -> (crate::app::testkit::FakeApi, Arc<Mutex<ThemeDocument>>) {
        use crate::app::testkit::{FakeApi, Reply, workspace};
        let saved = Arc::new(Mutex::new(doc));
        let store = saved.clone();
        let api = FakeApi::with_gateway(true, move |method, path, body| {
            let mut doc = store.lock();
            match (method, path) {
                ("PUT", "/me/themes/v2") => {
                    *doc = serde_json::from_str(body).expect("a document");
                    doc.revision += 1;
                }
                ("GET", "/me/themes/v2") => {}
                _ => return workspace(method, path),
            }
            Some(Reply::json(serde_json::to_value(&*doc).unwrap()))
        });
        (api, saved)
    }

    /// Opens the menu of the theme `name`: its button is there while the
    /// pointer is on the theme.
    pub(crate) fn open_menu(h: &mut Window<'_>, name: &str) {
        use crate::app::testkit::{wait_for, wait_until_idle};
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        wait_for(h, name, |h| {
            h.query_by_role_and_label(Role::RadioButton, name).is_some()
        });
        h.get_by_role_and_label(Role::RadioButton, name)
            .scroll_to_me();
        wait_until_idle(h);
        let at = h.get_by_role_and_label(Role::RadioButton, name).rect();
        h.hover_at(at.center());
        h.run_steps(2);
        click_role(h, Role::Button, &texts::menu_label(name));
    }

    /// GEL-911: "Eigenes Theme erstellen" opens the editor as a view of its
    /// own, with the name selected, so that typing names it; "Kopieren" in a
    /// theme's menu does the same with that theme. Neither shows the gallery
    /// beside it, and "Zurück" leads there again.
    #[test]
    fn an_own_theme_starts_in_a_view_of_its_own() {
        use crate::app::testkit::{focused_label, launcher, wait_for, wait_until_idle};
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-new");
        let (api, _saved) = account(ThemeDocument::default());
        let mut h = launcher(&api, "/settings/themes");
        h.set_size(vec2(960.0, 540.0));
        let nord = |h: &Window<'_>| {
            h.query_by_role_and_label(Role::RadioButton, "Nord")
                .is_some()
        };
        wait_for(&mut h, "the gallery", nord);
        assert_eq!(
            h.query_all_by_role_and_label(Role::Button, texts::action_new())
                .count(),
            1
        );
        click_role(&mut h, Role::Button, texts::action_new());
        wait_for(&mut h, "the editor", |h| draft(h).is_some());
        wait_until_idle(&mut h);
        assert!(!nord(&h), "the gallery is gone");
        assert_eq!(focused_label(&h).as_deref(), Some(texts::editor_name()));
        assert_eq!(draft(&h).unwrap().name, "Gelabber Dunkel – Eigene");
        h.get_by_role_and_label(Role::TextInput, texts::editor_name())
            .type_text("Abend");
        h.run_steps(2);
        assert_eq!(draft(&h).unwrap().name, "Abend", "typed over the old one");
        click_last(&mut h, Role::Button, "Zurück");
        click_role(&mut h, Role::Button, texts::draft_discard());
        wait_for(&mut h, "the gallery", |h| nord(h) && draft(h).is_none());

        open_menu(&mut h, "Catppuccin Latte");
        click_role(&mut h, Role::MenuItem, texts::action_copy());
        wait_for(&mut h, "the copy", |h| {
            draft(h).is_some_and(|t| t.name == "Catppuccin Latte – Eigene")
        });
    }

    /// GEL-911: in the smallest window a theme's picture is wide enough to
    /// see, its name is whole and it can be clicked; the editor's fields and
    /// both its buttons are in the window, the fields above the buttons.
    #[test]
    fn themes_can_be_chosen_and_made_in_the_smallest_window() {
        use crate::app::testkit::{launcher, wait_for, wait_until_idle};
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-small");
        let (api, saved) = account(ThemeDocument::default());
        let mut h = launcher(&api, "/settings/themes");
        let window = vec2(480.0, 360.0);
        h.set_size(window);
        wait_for(&mut h, "the gallery", |h| {
            h.query_by_role_and_label(Role::RadioButton, "Nord")
                .is_some()
        });
        wait_until_idle(&mut h);
        for tile in h.query_all_by_role(Role::RadioButton) {
            let rect = tile.rect();
            assert!(rect.width() >= 150.0, "{rect:?}");
            assert!(rect.left() >= 0.0 && rect.right() <= window.x, "{rect:?}");
        }
        h.get_by_role_and_label(Role::RadioButton, "Nord")
            .scroll_to_me();
        wait_until_idle(&mut h);
        click_role(&mut h, Role::RadioButton, "Nord");
        wait_for(&mut h, "Nord", |_| saved.lock().active == "nord");

        open_menu(&mut h, "Nord");
        click_role(&mut h, Role::MenuItem, texts::action_copy());
        wait_for(&mut h, "the editor", |h| draft(h).is_some());
        wait_until_idle(&mut h);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, window);
        let save = h
            .get_by_role_and_label(Role::Button, texts::editor_save())
            .rect();
        let name = h
            .get_by_role_and_label(Role::TextInput, texts::editor_name())
            .rect();
        assert!(screen.contains_rect(save), "{save:?}");
        assert!(screen.contains_rect(name) && name.bottom() <= save.top());
        click_role(&mut h, Role::Button, texts::editor_save());
        wait_for(&mut h, "the own theme", |h| {
            draft(h).is_none() && saved.lock().custom_themes.len() == 1
        });
    }

    /// GEL-911: "Hell" and "Dunkel" each bring back the theme last chosen
    /// for them, and "System" follows the device between the two.
    #[test]
    fn light_and_dark_remember_their_theme() {
        use crate::app::testkit::{launcher, wait_for};
        use egui::accesskit::Role;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-remember");
        let (api, saved) = account(ThemeDocument::default());
        let mut h = launcher(&api, "/settings/appearance");
        h.set_size(vec2(1280.0, 1000.0));
        for (choice, active) in [
            ("Nord", "nord"),
            ("Hell", "light"),
            ("Catppuccin Latte", "catppuccin-latte"),
            ("Dunkel", "nord"),
            ("Hell", "catppuccin-latte"),
            ("System", "system"),
        ] {
            click_role(&mut h, Role::RadioButton, choice);
            wait_for(&mut h, choice, |_| saved.lock().active == active);
        }
        let pair = saved.lock().system.clone();
        assert_eq!((&*pair.light, &*pair.dark), ("catppuccin-latte", "nord"));
        crate::theme::set_os_dark(&h.ctx, true);
        wait_for(&mut h, "Nord", |h| {
            Theme::of(&h.ctx).definition.id == "nord"
        });
        crate::theme::set_os_dark(&h.ctx, false);
        wait_for(&mut h, "Latte", |h| {
            Theme::of(&h.ctx).definition.id == "catppuccin-latte"
        });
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
        let unsynced = texts::error_offline();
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
        let mut harness = launcher(&api, "/settings/appearance");
        harness.set_size(vec2(1280.0, 1600.0));
        let hinted = |h: &Window<'_>| h.query_by_label(texts::contrast_hint_text()).is_some();
        let dismissed = |h: &Window<'_>| super::super::prefs::get(&h.ctx).contrast_hint_dismissed;
        wait_for(&mut harness, "the area", |h| {
            h.query_by_role_and_label(Role::RadioButton, "Nord")
                .is_some()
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
        use crate::app::testkit::{
            FakeApi, Reply, launcher, wait_for, wait_for_label, wait_for_text,
        };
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
        click_role(&mut h, Role::Button, texts::action_new());
        wait_for(&mut h, "the draft", |h| draft(h).is_some());
        click_role(&mut h, Role::Button, texts::editor_gradients());
        click_last(&mut h, Role::Switch, texts::gradient_background());
        wait_for(&mut h, "the gradient", |h| {
            draft(h).is_some_and(|t| t.version == 2 && t.gradients.is_some())
        });
        let second = texts::gradient_to(texts::gradient_background());
        wait_for_label(&mut h, &texts::color_hex_label(&second));

        let mut unreadable = draft(&h).unwrap();
        let white = ThemeGradient {
            to: "#ffffff".into(),
            angle: 90,
        };
        with_gradient(&mut unreadable, Area::Background, Some(white));
        let state = super::super::page_state(&h.ctx);
        state.lock().themes.edits.as_mut().unwrap().theme = unreadable;
        wait_for_text(&mut h, texts::gradient_blocked());
        let save = h.get_by_role_and_label(Role::Button, texts::editor_save());
        assert!(save.accesskit_node().is_disabled());
        click_role(&mut h, Role::Button, texts::contrast_fix());
        wait_for(&mut h, "a readable draft", |h| {
            h.query_by_label_contains(texts::gradient_blocked())
                .is_none()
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

        go(&mut h, "/settings/appearance#server-accents");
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

    /// "Eigenes Theme auf diesem Gerät" starts from the account's theme and
    /// leaves that alone from then on; and the editor gives the sidebars
    /// text colours of their own.
    #[test]
    fn a_device_has_its_own_theme_and_sidebars_their_own_text() {
        use crate::app::testkit::{launcher, wait_for};
        use egui::accesskit::Role;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-area");
        let (api, saved) = account(ThemeDocument {
            revision: 1,
            active: "system".into(),
            ..ThemeDocument::default()
        });
        let mut harness = launcher(&api, "/settings/appearance#device-theme");
        harness.set_size(vec2(1280.0, 1600.0));
        click_last(&mut harness, Role::Switch, texts::device_label());
        let own = |h: &Window<'_>| super::super::prefs::get(&h.ctx).device_theme.clone();
        wait_for(&mut harness, "the switch", |h| {
            own(h).as_deref() == Some("system")
        });
        click_role(&mut harness, Role::RadioButton, "Dunkel");
        wait_for(&mut harness, "the device's", |h| {
            own(h).as_deref() == Some("dark")
        });
        assert_eq!(saved.lock().active, "system");

        let app = harness.state_mut().app().expect("signed in");
        app.navigate("/settings/themes");
        click_role(&mut harness, Role::Button, texts::action_new());
        wait_for(&mut harness, "the draft", |h| draft(h).is_some());
        click_role(&mut harness, Role::Button, texts::editor_colors());
        click_last(&mut harness, Role::Switch, texts::editor_sidebars());
        wait_for(&mut harness, "the sidebars' colours", |h| {
            draft(h).is_some_and(|t| t.version == 2 && t.colors.sidebar_text.is_some())
        });
    }

    /// GEL-840: "delete?" deletes the theme it names, also when another
    /// device chose another one before the answer.
    #[test]
    fn the_theme_named_in_the_question_is_deleted() {
        use crate::app::testkit::{launcher, wait_for_label, wait_until};
        use egui::accesskit::Role;
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("themes-delete-named");
        let custom = |name: &str| gelabber_client::Theme {
            name: name.into(),
            ..copy_theme(&preset("nord"))
        };
        let (named, other) = (custom("Abend"), custom("Morgen"));
        let (api, saved) = account(ThemeDocument {
            revision: 1,
            active: named.id.clone(),
            custom_themes: vec![named, other.clone()],
            ..ThemeDocument::default()
        });
        let mut harness = launcher(&api, "/settings/themes");
        harness.set_size(vec2(1280.0, 1600.0));
        open_menu(&mut harness, "Abend");
        click_role(&mut harness, Role::MenuItem, "Löschen");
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
