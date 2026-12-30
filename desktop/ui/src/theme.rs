//! The design tokens of web/src (the `--lr-*` variables of
//! theme/model.ts `themeVariables` plus the fixed ones in index.css), derived
//! the same way from a theme's colours. The active [`Theme`] lives in the
//! egui context; [`Theme::of`] reads it. A theme with its own text on the
//! sidebars is two palettes: [`in_sidebar`] and [`on_page`] say which one
//! what they draw takes.

use std::sync::Arc;

use egui::{Color32, CornerRadius, Shadow};

use crate::gradient::{Angle, Area, Gradient, Gradients, stops};

mod blend;

pub use blend::{Blend, fade_to, step};

/// `mode` of a theme definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
}

/// `style` of a theme definition: radii and the font family follow it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Clear,
    Soft,
    Terminal,
}

/// How much of the themes' colour this device shows (GEL-248; model.ts
/// `SATURATIONS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Saturation {
    #[default]
    Full,
    ThreeQuarters,
    Half,
    None,
}

impl Saturation {
    pub const ALL: [Self; 4] = [Self::Full, Self::ThreeQuarters, Self::Half, Self::None];

    /// As it is stored.
    pub fn key(self) -> &'static str {
        match self {
            Self::Full => "100",
            Self::ThreeQuarters => "75",
            Self::Half => "50",
            Self::None => "0",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    pub fn label(self) -> &'static str {
        use gelabber_i18n::settings as texts;
        match self {
            Self::Full => texts::appearance_saturation_s100(),
            Self::ThreeQuarters => texts::appearance_saturation_s75(),
            Self::Half => texts::appearance_saturation_s50(),
            Self::None => texts::appearance_saturation_s0(),
        }
    }

    /// `color` with this share of its HSL saturation: hue and lightness stay
    /// (model.ts `fade`).
    pub fn fade(self, color: Color32) -> Color32 {
        let factor = match self {
            Self::Full => return color,
            Self::ThreeQuarters => 0.75,
            Self::Half => 0.5,
            Self::None => 0.0,
        };
        let [r, g, b] = [color.r(), color.g(), color.b()].map(f64::from);
        let grey = (r.max(g).max(b) + r.min(g).min(b)) / 2.0;
        let ch = |v: f64| (grey + (v - grey) * factor).round() as u8;
        Color32::from_rgb(ch(r), ch(g), ch(b))
    }
}

/// The editable colours (theme/model.ts `ThemeColors`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseColors {
    pub background: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub rail: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub border: Color32,
    /// Text on the sidebars (`panel`, `rail`) in place of `text` and
    /// `muted`.
    pub sidebars: Option<SidebarInk>,
}

/// The sidebars' own text and secondary text (`sidebarText`,
/// `sidebarMuted`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidebarInk {
    pub text: Color32,
    pub muted: Color32,
}

/// A theme as stored and shared (`ThemeDefinition`).
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub style: Style,
    pub colors: BaseColors,
    pub gradients: Gradients,
}

impl Definition {
    /// "Gelabber Dunkel", the default (theme/defaults.json), named in the
    /// interface's language.
    pub fn dark() -> Self {
        Self {
            id: "dark".into(),
            name: gelabber_i18n::themes::preset_dark().into(),
            mode: Mode::Dark,
            style: Style::Clear,
            colors: BaseColors {
                background: hex(0x1f2324),
                panel: hex(0x191c1d),
                surface: hex(0x2d3235),
                rail: hex(0x131617),
                text: hex(0xeef0ee),
                muted: hex(0xa4abb1),
                accent: hex(0xf3b752),
                border: hex(0x343a3d),
                sidebars: None,
            },
            gradients: Gradients::default(),
        }
    }

    /// "Gelabber Hell", named in the interface's language.
    pub fn light() -> Self {
        Self {
            id: "light".into(),
            name: gelabber_i18n::themes::preset_light().into(),
            mode: Mode::Light,
            style: Style::Clear,
            colors: BaseColors {
                background: hex(0xfaf8f4),
                panel: hex(0xefeae2),
                surface: hex(0xe9e3da),
                rail: hex(0xe6e0d6),
                text: hex(0x252829),
                muted: hex(0x5c646b),
                accent: hex(0xe8a638),
                border: hex(0xdcd6cc),
                sidebars: None,
            },
            gradients: Gradients::default(),
        }
    }

    /// "Gelabber Hell mit dunklen Seitenleisten": the light page with the
    /// dark theme's sidebars.
    pub fn light_dark_sidebars() -> Self {
        let (light, dark) = (Self::light(), Self::dark().colors);
        Self {
            id: "light-dark-sidebars".into(),
            name: gelabber_i18n::themes::preset_light_dark_sidebars().into(),
            colors: BaseColors {
                panel: dark.panel,
                rail: dark.rail,
                sidebars: Some(SidebarInk {
                    text: dark.text,
                    muted: dark.muted,
                }),
                ..light.colors
            },
            ..light
        }
    }

    /// The high-contrast presets (GEL-248), named in the interface's
    /// language.
    pub fn high_contrast(mode: Mode) -> Self {
        let (id, name, colors) = match mode {
            Mode::Light => (
                "high-contrast-light",
                gelabber_i18n::themes::preset_high_contrast_light(),
                BaseColors {
                    background: hex(0xffffff),
                    panel: hex(0xf7f7f7),
                    surface: hex(0xededed),
                    rail: hex(0xf2f2f2),
                    text: hex(0x000000),
                    muted: hex(0x333333),
                    accent: hex(0x7a4a00),
                    border: hex(0x595959),
                    sidebars: None,
                },
            ),
            Mode::Dark => (
                "high-contrast-dark",
                gelabber_i18n::themes::preset_high_contrast_dark(),
                BaseColors {
                    background: hex(0x000000),
                    panel: hex(0x0a0a0a),
                    surface: hex(0x1a1a1a),
                    rail: hex(0x050505),
                    text: hex(0xffffff),
                    muted: hex(0xd6d6d6),
                    accent: hex(0xffc65c),
                    border: hex(0x999999),
                    sidebars: None,
                },
            ),
        };
        Self {
            id: id.into(),
            name: name.into(),
            mode,
            style: Style::Clear,
            colors,
            gradients: Gradients::default(),
        }
    }

    /// Whether this is a high-contrast theme, told by its colours, so a copy
    /// of such a preset is one too (model.ts `isHighContrast`): text at 7:1
    /// and borders at 4.5:1 on every area.
    pub fn is_high_contrast(&self) -> bool {
        let c = &self.colors;
        c.sidebars.is_none()
            && [c.background, c.panel, c.surface, c.rail]
                .iter()
                .all(|area| {
                    contrast(c.text, *area) >= HIGH.text
                        && contrast(c.muted, *area) >= HIGH.text
                        && contrast(c.border, *area) >= HIGH.edge
                })
    }

    /// The gradients it draws: a high-contrast theme stays flat (model.ts
    /// `gradientsShown`).
    fn gradients_shown(&self) -> Gradients {
        if self.gradients.any() && self.is_high_contrast() {
            Gradients::default()
        } else {
            self.gradients
        }
    }

    /// What text on the page is checked against (model.ts `stops`).
    fn page_stops(&self) -> Vec<Color32> {
        stops(self.colors.background, self.gradients_shown().background)
    }

    fn sidebar_stops(&self) -> Vec<Color32> {
        stops(self.colors.panel, self.gradients_shown().sidebar)
    }

    fn accent_stops(&self) -> Vec<Color32> {
        stops(self.colors.accent, self.gradients_shown().accent)
    }

    /// The contrast this theme keeps at least.
    fn floors(&self) -> Floors {
        if self.is_high_contrast() {
            HIGH
        } else {
            NORMAL
        }
    }

    /// This theme as a device shows it (model.ts `fadeTheme`): its colours
    /// with less saturation, then readable again, a high-contrast theme as
    /// much as before. The colours derived from them fade in
    /// [`Theme::shown`].
    pub fn faded(self, saturation: Saturation) -> Self {
        if saturation == Saturation::Full {
            return self;
        }
        let floors = self.floors();
        let c = self.colors;
        let fade = |color| saturation.fade(color);
        let colors = BaseColors {
            background: fade(c.background),
            panel: fade(c.panel),
            surface: fade(c.surface),
            rail: fade(c.rail),
            text: fade(c.text),
            muted: fade(c.muted),
            accent: fade(c.accent),
            border: fade(c.border),
            sidebars: c.sidebars.map(|ink| SidebarInk {
                text: fade(ink.text),
                muted: fade(ink.muted),
            }),
        };
        let gradients = self.gradients.map(|g| Gradient {
            to: fade(g.to),
            ..g
        });
        fix_contrast(
            Self {
                colors,
                gradients,
                ..self
            },
            floors,
        )
    }

    /// What it draws outside the sidebars (model.ts `chatPalette`): `panel`
    /// and `rail` belong to sidebars with their own text, so cards, fields
    /// and menus take a tone between the page and its surfaces.
    fn page_palette(&self) -> Self {
        let c = self.colors;
        if c.sidebars.is_none() {
            return self.clone();
        }
        Self {
            colors: BaseColors {
                panel: mix(c.background, c.surface, 1.0 / 3.0),
                rail: mix(c.background, c.surface, 2.0 / 3.0),
                sidebars: None,
                ..c
            },
            gradients: Gradients {
                sidebar: None,
                ..self.gradients
            },
            ..self.clone()
        }
    }

    /// The sidebars as a whole theme on `panel` and `rail` (model.ts
    /// `sidebarPalette`); `None` when they are drawn like the rest.
    fn sidebar_palette(&self) -> Option<Self> {
        let c = self.colors;
        let SidebarInk { text, muted } = c.sidebars?;
        Some(Self {
            mode: if is_dark_tone(c.panel) {
                Mode::Dark
            } else {
                Mode::Light
            },
            colors: BaseColors {
                background: c.rail,
                surface: mix(c.panel, text, 0.05),
                text,
                muted,
                border: mix(c.panel, text, 0.08),
                sidebars: None,
                ..c
            },
            gradients: Gradients {
                background: None,
                ..self.gradients
            },
            ..self.clone()
        })
    }
}

/// Every colour a screen may use, resolved for one palette.
///
/// Four surfaces lie on one another, each a step nearer: `rail`, `panel`
/// (the sidebars), `bg` (the content) and `elevated` (a bar over it).
///
/// What floats is drawn in a palette of its own ([`on_page`]), like a window:
/// `elevated` and the fields are as dark as the sidebars, the edge is `rim`,
/// the lines are `border`, and `hover` and `selected` are one band of
/// `surface`.
///
/// `accent` is for what waits for someone, where someone is, and the one
/// main action of a page; a choice is `selected`. `online` is green, `live`
/// coral and `danger` red, and nothing else is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub rail: Color32,
    pub elevated: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub subtle: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    /// Round what floats, and round the fields and buttons in it: clearly
    /// brighter than the lines inside it, which are `border`.
    pub rim: Color32,
    /// The line between two of the surfaces, transparent where they set
    /// themselves apart ([`crate::widgets::edge_h`]).
    pub edge: Color32,
    pub accent: Color32,
    pub accent_ink: Color32,
    pub accent_text: Color32,
    pub focus: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub online: Color32,
    pub online_text: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub on_danger: Color32,
    /// `--lr-live`: the on-air coral, a fill.
    pub live: Color32,
    /// `--lr-on-live`: text on [`Colors::live`].
    pub on_live: Color32,
    /// `--lr-live-text`: the coral for text and icons on the surfaces.
    pub live_text: Color32,
    /// Unmultiplied `--lr-backdrop`.
    pub backdrop: Color32,
    pub speaking: Color32,
    /// `--lr-tile-1` … `--lr-tile-8`.
    pub tiles: [Color32; 8],
    /// `--lr-role-*`, by [`gelabber_client::RoleColor::PALETTE`]
    /// ([`Theme::role_color`]).
    pub roles: [Color32; 12],
    /// The same for names, by [`gelabber_client::RoleColor::PALETTE`]: the
    /// role's hue, as dark or as light as it takes to read at 4.5:1 on every
    /// surface names sit on, rows on hover included.
    pub role_names: [Color32; 12],
    pub code: CodeColors,
}

/// `--lr-code-*`: code in messages (GEL-334), by the theme's mode. Every
/// built-in theme takes them as they are; a custom one keeps them readable
/// on its panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeColors {
    pub keyword: Color32,
    pub string: Color32,
    pub comment: Color32,
    pub number: Color32,
    pub function: Color32,
    pub punctuation: Color32,
}

impl CodeColors {
    fn on(panel: Color32, mode: Mode, saturation: Saturation, ratio: f64) -> Self {
        let readable = |dark: u32, light: u32| {
            let color = hex(if mode == Mode::Dark { dark } else { light });
            ensure_contrast(saturation.fade(color), &[panel], ratio)
        };
        Self {
            keyword: readable(0xc9a8f5, 0x7a3fb0),
            string: readable(0x9bd18b, 0x2f6b2a),
            comment: readable(0x9fa8ae, 0x5f666c),
            number: readable(0xf2ab78, 0x9a4510),
            function: readable(0x82bdf2, 0x1f5fa8),
            punctuation: readable(0xb3bcc2, 0x50575d),
        }
    }
}

/// `--lr-radius-*` in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    /// A mark: a badge, a swatch.
    pub xs: f32,
    /// A control: a button, a field, a row.
    pub sm: f32,
    /// A card or a menu.
    pub lg: f32,
    /// A dialog.
    pub xl: f32,
    pub full: f32,
}

/// `--lr-field-*` (#561): every text field's frame, as theme/model.ts
/// derives it. Paint the box with [`FieldTokens::bg`], a 1px [`FieldTokens::border`]
/// (`border_focus` while focused) and, in focus,
/// [`crate::widgets::field_focus_ring`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldTokens {
    pub bg: Color32,
    pub border: Color32,
    pub border_focus: Color32,
    pub radius: f32,
}

/// A CSS radius in px as an egui corner radius.
pub fn corner(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// Which of a theme's palettes: the page with its sidebars, or what floats
/// over them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Page,
    Raised,
}

/// The active theme: resolved colours, radii and shadows.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub definition: Definition,
    /// The sidebars of a theme with its own text on them ([`in_sidebar`]).
    pub sidebars: Option<Arc<Theme>>,
    /// What floats over the page ([`on_page`]); none in that palette itself.
    pub raised: Option<Arc<Theme>>,
    /// Whether this is the palette of what floats.
    pub floats: bool,
    pub c: Colors,
    /// Those of this palette; [`crate::gradient`] draws them.
    pub gradients: Gradients,
    pub radius: Radii,
    /// `--lr-field-*`: text fields.
    pub field: FieldTokens,
    /// `--lr-shadow-1`: menus, popovers, tooltips.
    pub shadow_1: Shadow,
    /// `--lr-shadow-2`: dialogs, toasts, sticky bars.
    pub shadow_2: Shadow,
    /// Primary button hover: accent through `filter: brightness(1.07)`.
    pub primary_hover: Color32,
    /// Danger button hover: `brightness(1.1)`.
    pub danger_hover: Color32,
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    pub fn dark() -> Self {
        Self::from_definition(Definition::dark())
    }

    pub fn light() -> Self {
        Self::from_definition(Definition::light())
    }

    pub fn is_dark(&self) -> bool {
        self.definition.mode == Mode::Dark
    }

    /// `definition` in its full colours.
    pub fn from_definition(definition: Definition) -> Self {
        Self::shown(definition, Saturation::Full)
    }

    /// `themeVariables(fadeTheme(fixContrast(definition)))` from
    /// theme/model.ts.
    pub fn shown(definition: Definition, saturation: Saturation) -> Self {
        let definition = fixed(definition).faded(saturation);
        let sidebars = definition.sidebar_palette();
        let of = |palette, layer| Self::of_palette(palette, saturation, layer);
        let page = definition.page_palette();
        Self {
            sidebars: sidebars.map(|palette| Arc::new(of(palette, Layer::Page))),
            raised: Some(Arc::new(
                of(page.clone(), Layer::Raised).named(definition.clone()),
            )),
            ..of(page, Layer::Page).named(definition)
        }
    }

    /// The tokens of one palette, already faded to `saturation`; without
    /// sidebars of its own.
    fn of_palette(definition: Definition, saturation: Saturation, layer: Layer) -> Self {
        let c = definition.colors;
        let floor = definition.floors();
        let own = |rgb: u32| saturation.fade(hex(rgb));
        let dark = definition.mode == Mode::Dark;
        let (page, panel) = (definition.page_stops(), definition.sidebar_stops());
        let elevated = if dark {
            // Nearer than the nearest of the two.
            let nearest = if luminance(c.panel) > luminance(c.background) {
                c.panel
            } else {
                c.background
            };
            mix(nearest, c.text, 0.055)
        } else {
            mix(c.background, Color32::WHITE, 0.6)
        };
        // What floats is as dark as the sidebars, or as light as the page can be.
        let elevated = match layer {
            Layer::Raised if dark => c.panel,
            _ => elevated,
        };
        // Rows lie on the sidebars and on the page; a band in what floats
        // shows also where the theme's own surface lies close.
        let (surface, rows) = match layer {
            Layer::Page => (c.surface, mix(c.panel, c.background, 0.5)),
            Layer::Raised => {
                let band = std::iter::once(c.surface)
                    .chain((4..=20).map(|p| mix(elevated, c.text, f64::from(p) / 100.0)))
                    .find(|band| contrast(*band, elevated) >= 1.12)
                    .unwrap_or(c.surface);
                (band, elevated)
            }
        };
        // Stronger where the sidebars and the page lie further apart.
        let lift = (8..=20)
            .map(|percent| f64::from(percent) / 100.0)
            .find(|lift| {
                let row = mix(rows, c.text, *lift);
                let under = [c.panel, c.background];
                layer == Layer::Raised || under.iter().all(|on| contrast(row, *on) >= 1.05)
            })
            .unwrap_or(0.2);
        let (hover, selected) = match layer {
            Layer::Page => (mix(rows, c.text, lift), mix(rows, c.text, lift + 0.05)),
            Layer::Raised => (surface, surface),
        };
        // The page, the sidebars and `surface`; the sidebars and `surface`.
        let areas = [&page[..], &panel, &[surface]].concat();
        let lists = [&panel[..], &[surface]].concat();
        // Where the themes' own surfaces lie too close, or lines are what
        // someone needs, a line parts them.
        let apart = |a: &[Color32], b: &[Color32]| {
            a.iter()
                .all(|a| b.iter().all(|b| contrast(*a, *b) >= 1.045))
        };
        let edge = if floor == HIGH || !apart(&[c.rail], &panel) || !apart(&panel, &page) {
            c.border
        } else {
            Color32::TRANSPARENT
        };
        let online = ensure_contrast(
            own(if dark { 0x85d69b } else { 0x287a45 }),
            &areas,
            floor.edge,
        );
        let accent_text =
            ensure_contrast(c.accent, &[&areas[..], &[selected]].concat(), floor.text);
        let muted = ensure_contrast(
            c.muted,
            &[&lists[..], &[hover, selected]].concat(),
            floor.text,
        );
        // On air: a warm coral apart from the danger red and the accent; it
        // stands out from the surfaces (3:1) unless that costs its ink 4.5:1.
        let coral = saturation.fade(live_apart_from(
            if dark { hex(0xff7b5c) } else { hex(0xdb5b24) },
            c.accent,
        ));
        let live = readable_fill(ensure_contrast(coral, &areas, floor.edge), floor.text);
        // Hints, timestamps and disabled labels sit on every surface: fields on
        // the page colour, lists and disabled buttons on `surface`, rows on hover.
        let subtle = ensure_contrast(
            mix(muted, c.background, 0.25),
            &[&areas[..], &[elevated, hover]].concat(),
            floor.text,
        );
        let border_strong = ensure_contrast(
            mix(c.border, c.text, 0.35),
            &[&areas[..], &[elevated]].concat(),
            floor.edge,
        );
        let rim = if floor == HIGH {
            border_strong
        } else {
            let least = if dark { 2.1 } else { 1.7 };
            (14..=60)
                .map(|percent| mix(c.border, c.text, f64::from(percent) / 100.0))
                .find(|rim| contrast(*rim, elevated) >= least)
                .unwrap_or(border_strong)
        };
        let tiles = TILE_HUES.map(|hue| {
            let tile = saturation.fade(if dark {
                hsl(hue, 0.3, 0.3)
            } else {
                hsl(hue, 0.45, 0.85)
            });
            (0..=100)
                .step_by(5)
                .map(|step| mix(tile, c.background, f64::from(step) / 100.0))
                .find(|next| contrast(c.text, *next) >= floor.text)
                .unwrap_or(c.background)
        });
        let roles = gelabber_client::RoleColor::PALETTE
            .map(|role| saturation.fade(role.hex().map_or(c.text, hex)));
        let named_on = [&areas[..], &[elevated, hover]].concat();
        let role_names = roles.map(|color| readable_hue(color, &named_on, floor.text));
        let veil = |rgb: u32, alpha: u8| {
            let c = own(rgb);
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
        };
        let colors = Colors {
            bg: c.background,
            panel: c.panel,
            surface,
            rail: c.rail,
            elevated,
            text: c.text,
            muted,
            subtle,
            border: c.border,
            border_strong,
            rim,
            edge,
            accent: c.accent,
            accent_ink: readable_ink(&definition.accent_stops()),
            accent_text,
            focus: accent_text,
            hover,
            selected,
            online,
            online_text: ensure_contrast(online, &lists, floor.text),
            // Short texts take it too: a high-contrast theme keeps it at its
            // floor for text.
            warning: ensure_contrast(
                own(0xd8a657),
                &areas,
                if floor == HIGH {
                    floor.text
                } else {
                    floor.edge
                },
            ),
            danger: ensure_contrast(
                own(if dark { 0xf39b98 } else { 0xa12b29 }),
                &areas,
                floor.text,
            ),
            danger_bg: ensure_contrast(
                own(if dark { 0x8f302d } else { 0xb33b38 }),
                &[Color32::WHITE],
                floor.text,
            ),
            on_danger: Color32::WHITE,
            live,
            on_live: readable_ink(&[live]),
            live_text: ensure_contrast(live, &areas, floor.text),
            backdrop: veil(0x0b0d0e, 140),
            speaking: online,
            tiles,
            roles,
            role_names,
            code: CodeColors::on(c.panel, definition.mode, saturation, floor.text),
        };
        let [xs, sm, lg, xl] = match (layer, definition.style) {
            (Layer::Page, Style::Clear) => [4.0, 6.0, 10.0, 14.0],
            (Layer::Page, Style::Soft) => [6.0, 10.0, 16.0, 20.0],
            (Layer::Page, Style::Terminal) => [1.0, 2.0, 2.0, 3.0],
            (Layer::Raised, Style::Clear) => [4.0, 4.0, 6.0, 6.0],
            (Layer::Raised, Style::Soft) => [6.0, 8.0, 10.0, 10.0],
            (Layer::Raised, Style::Terminal) => [0.0; 4],
        };
        let shadow = |y: i8, blur: u8, color: Color32| Shadow {
            offset: [0, y],
            blur,
            spread: 0,
            color,
        };
        let (shadow_1, shadow_2) = if layer == Layer::Raised {
            // On a light page the same black would look like dirt.
            let black = if dark { 102 } else { 46 };
            let one = shadow(8, 24, Color32::from_black_alpha(black));
            (one, one)
        } else if dark {
            (
                shadow(8, 24, Color32::from_black_alpha(82)),
                shadow(18, 48, Color32::from_black_alpha(128)),
            )
        } else {
            (
                shadow(8, 24, veil(0x3c2d14, 31)),
                shadow(18, 48, veil(0x3c2d14, 46)),
            )
        };
        Self {
            c: colors,
            gradients: definition.gradients_shown(),
            field: {
                let (bg, border) = match layer {
                    Layer::Page => (colors.panel, colors.border_strong),
                    Layer::Raised => (colors.elevated, colors.rim),
                };
                FieldTokens {
                    bg,
                    border,
                    // Brighter while someone writes; the accent is the keyboard's.
                    border_focus: mix(colors.border_strong, colors.text, 0.5),
                    radius: sm,
                }
            },
            radius: Radii {
                xs,
                sm,
                lg,
                xl,
                full: 999.0,
            },
            shadow_1,
            shadow_2,
            primary_hover: brightness(c.accent, 1.07),
            danger_hover: brightness(colors.danger_bg, 1.1),
            definition,
            sidebars: None,
            raised: None,
            floats: layer == Layer::Raised,
        }
    }

    /// These tokens as those of the whole `definition`.
    fn named(self, definition: Definition) -> Self {
        Self { definition, ..self }
    }

    /// The active theme of `ctx` (dark until [`set`] installs another).
    pub fn of(ctx: &egui::Context) -> Arc<Theme> {
        ctx.data(|d| d.get_temp::<Arc<Theme>>(egui::Id::NULL))
            .unwrap_or_else(|| {
                let theme = Arc::new(Theme::dark());
                ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, theme.clone()));
                theme
            })
    }

    /// `--lr-role-*`: a role's colour, for dots and swatches, the same in
    /// every theme but faded with it; dots get an inset `border` ring so they
    /// stay visible on light themes. `None` for a role without a colour,
    /// which shows no dot. A name takes [`Theme::role_name`].
    pub fn role_color(&self, color: gelabber_client::RoleColor) -> Option<Color32> {
        let at = gelabber_client::RoleColor::PALETTE
            .iter()
            .position(|c| *c == color)?;
        Some(self.c.roles[at])
    }

    /// A name's colour for its role, readable in every theme. A role without
    /// a colour gives none.
    pub fn role_name(&self, color: gelabber_client::RoleColor) -> Option<Color32> {
        let at = gelabber_client::RoleColor::PALETTE
            .iter()
            .position(|c| *c == color)?;
        Some(self.c.role_names[at])
    }

    /// What a name is drawn in (GEL-82): its role's colour or gradient, or
    /// the person's own colour; `None` for the place's own text colour.
    pub fn name_fill(&self, paint: gelabber_client::NamePaint) -> Option<NameFill> {
        use gelabber_client::NamePaint;
        match paint {
            NamePaint::Plain => None,
            NamePaint::Role {
                color,
                color2: None,
            }
            | NamePaint::Own(color) => self.role_name(color).map(NameFill::Solid),
            NamePaint::Role {
                color,
                color2: Some(to),
            } => {
                let ends = self.role_name(color).zip(self.role_name(to));
                ends.map(|(a, b)| NameFill::Gradient(a, b))
            }
        }
    }

    /// `--lr-tile-N` for a 1-based tone from `initials::tile_tone`/`person_tone`.
    pub fn tile(&self, tone: usize) -> Color32 {
        self.c.tiles[(tone.clamp(1, 8)) - 1]
    }
}

fn os_scheme_id() -> egui::Id {
    egui::Id::unique("gelabber-os-color-scheme")
}

/// The desktop's dark preference where egui gets none from the window
/// system (Linux: the Settings portal, platform/scheme.rs).
pub fn set_os_dark(ctx: &egui::Context, dark: bool) {
    ctx.data_mut(|d| d.insert_temp(os_scheme_id(), dark));
    ctx.request_repaint();
}

/// `prefers-color-scheme: dark`: the desktop's preference, else what egui
/// says, dark when nobody does.
pub fn system_dark(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(os_scheme_id()))
        .unwrap_or_else(|| ctx.system_theme() != Some(egui::Theme::Light))
}

/// What the desktop's theme says beyond light or dark (Linux:
/// platform/system_colors.rs). "System" shows it instead of Gelabber
/// Dunkel or Hell.
#[derive(Clone, Debug, PartialEq)]
pub enum DesktopPalette {
    /// Omarchy's current theme: its slug (`tokyo-night`) and its
    /// `colors.toml` as a theme.
    Omarchy { slug: String, colors: Definition },
    /// The KDE colour scheme (`kdeglobals`).
    Kde(Definition),
}

fn desktop_palette_id() -> egui::Id {
    egui::Id::unique("gelabber-desktop-palette")
}

fn os_accent_id() -> egui::Id {
    egui::Id::unique("gelabber-os-accent")
}

/// The desktop's palette, `None` where it has none (or no longer has one).
pub fn set_desktop_palette(ctx: &egui::Context, palette: Option<DesktopPalette>) {
    ctx.data_mut(|d| d.insert_temp(desktop_palette_id(), palette));
    ctx.request_repaint();
}

pub fn desktop_palette(ctx: &egui::Context) -> Option<DesktopPalette> {
    ctx.data(|d| d.get_temp::<Option<DesktopPalette>>(desktop_palette_id()))
        .flatten()
}

/// The desktop's accent colour (the Settings portal's `accent-color`).
pub fn set_os_accent(ctx: &egui::Context, accent: Option<Color32>) {
    ctx.data_mut(|d| d.insert_temp(os_accent_id(), accent));
    ctx.request_repaint();
}

pub fn os_accent(ctx: &egui::Context) -> Option<Color32> {
    ctx.data(|d| d.get_temp::<Option<Color32>>(os_accent_id()))
        .flatten()
}

/// Installs the dark default unless a theme is active already (a second
/// app on the same window keeps the one shown).
pub fn ensure(ctx: &egui::Context) {
    if ctx
        .data(|d| d.get_temp::<Arc<Theme>>(egui::Id::NULL))
        .is_none()
    {
        set(ctx, Theme::dark());
    }
}

/// Installs `theme` as the active one and restyles egui with it.
pub fn set(ctx: &egui::Context, theme: Theme) {
    blend::stop(ctx);
    install(ctx, Arc::new(theme));
}

fn install(ctx: &egui::Context, theme: Arc<Theme>) {
    // `--lr-font` follows the style: monospace for terminal themes.
    crate::fonts::set_family(
        ctx,
        if theme.definition.style == Style::Terminal {
            crate::fonts::Family::Terminal
        } else {
            crate::fonts::Family::Inter
        },
    );
    crate::style::apply(ctx, &theme);
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, theme));
}

fn page_id() -> egui::Id {
    egui::Id::unique("gelabber-page-theme")
}

/// Makes `active` the theme [`Theme::of`] reads; `page`: the one
/// [`on_page`] goes back to while a sidebar is drawn.
fn activate(ctx: &egui::Context, active: Arc<Theme>, page: Option<Arc<Theme>>) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::NULL, active);
        d.insert_temp(page_id(), page);
    });
}

/// Draws a sidebar: the server rail, the list beside the page, the user
/// panel, the member list. In a theme with its own text on the sidebars
/// `draw` finds their palette as the active theme.
pub fn in_sidebar<R>(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    use crate::widgets::scroll::{surface_of, surface_ui};
    let ctx = ui.ctx().clone();
    let page = Theme::of(&ctx);
    let own = page.sidebars.clone();
    let fill = own.as_ref().unwrap_or(&page).sidebar_fill();
    let mut side = surface_ui(ui, surface_of(fill));
    let Some(own) = own else {
        return draw(&mut side);
    };
    *side.visuals_mut() = crate::style::visuals(&own);
    activate(&ctx, own, Some(page.clone()));
    let out = draw(&mut side);
    activate(&ctx, page, None);
    out
}

/// Draws what opens over the app, a menu, tooltip or dialog: in the page's
/// palette, also when it opens from a sidebar, with the hover and the
/// surfaces of what floats.
pub fn on_page<R>(ctx: &egui::Context, draw: impl FnOnce() -> R) -> R {
    let page = ctx
        .data(|d| d.get_temp::<Option<Arc<Theme>>>(page_id()))
        .flatten();
    let under = Theme::of(ctx);
    let Some(raised) = page.as_ref().unwrap_or(&under).raised.clone() else {
        return draw();
    };
    activate(ctx, raised.clone(), None);
    let out = draw();
    // Unless a click in there chose another theme.
    if Arc::ptr_eq(&Theme::of(ctx), &raised) {
        activate(ctx, under, page);
    }
    out
}

const TILE_HUES: [f64; 8] = [18.0, 42.0, 88.0, 145.0, 188.0, 214.0, 258.0, 322.0];

/// `#rrggbb` as a colour.
pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// `color-mix(in srgb, a (1-t), b t)` and model.ts `mix`: a per-channel
/// lerp, rounded.
pub fn mix(a: Color32, b: Color32, t: f64) -> Color32 {
    let ch = |x: u8, y: u8| (f64::from(x) * (1.0 - t) + f64::from(y) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// CSS `filter: brightness(f)` on an opaque colour.
pub fn brightness(c: Color32, f: f64) -> Color32 {
    let ch = |x: u8| (f64::from(x) * f).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(ch(c.r()), ch(c.g()), ch(c.b()))
}

/// The colour a translucent `top` gives over the opaque `under`.
pub fn over(under: Color32, top: Color32, alpha: f64) -> Color32 {
    mix(under, top, alpha)
}

fn luminance(c: Color32) -> f64 {
    let lin = |v: u8| {
        let n = f64::from(v) / 255.0;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    };
    lin(c.r()) * 0.2126 + lin(c.g()) * 0.7152 + lin(c.b()) * 0.0722
}

/// WCAG contrast ratio.
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The least contrast `ink` has on one of `backgrounds`.
fn worst(ink: Color32, backgrounds: &[Color32]) -> f64 {
    backgrounds
        .iter()
        .map(|bg| contrast(ink, *bg))
        .fold(f64::INFINITY, f64::min)
}

const INK_DARK: Color32 = hex(0x111111);

/// White or near black, whichever reads better on the worst of
/// `backgrounds`.
pub(crate) fn readable_ink(backgrounds: &[Color32]) -> Color32 {
    if worst(Color32::WHITE, backgrounds) > worst(INK_DARK, backgrounds) {
        Color32::WHITE
    } else {
        INK_DARK
    }
}

/// `toneOf` (components/pageTone.ts): a page colour is dark where light
/// ink reads better on it.
pub fn is_dark_tone(background: Color32) -> bool {
    readable_ink(&[background]) == Color32::WHITE
}

/// The least contrast a theme keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Floors {
    /// Text on what it stands on.
    text: f64,
    /// Borders, dots and fills against what surrounds them.
    edge: f64,
}

const NORMAL: Floors = Floors {
    text: 4.5,
    edge: 3.0,
};
const HIGH: Floors = Floors {
    text: 7.0,
    edge: 4.5,
};

/// `fill`, moved away from its ink until that reads on it at `ratio`
/// (model.ts `readableFill`).
fn readable_fill(fill: Color32, ratio: f64) -> Color32 {
    let reads = |fill: Color32| contrast(readable_ink(&[fill]), fill) >= ratio;
    if reads(fill) {
        return fill;
    }
    let away = if is_dark_tone(fill) {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    (1..100)
        .map(|step| mix(fill, away, f64::from(step) / 100.0))
        .find(|fill| reads(*fill))
        .unwrap_or(away)
}

fn ensure_contrast(foreground: Color32, backgrounds: &[Color32], ratio: f64) -> Color32 {
    let passes = |c: Color32| backgrounds.iter().all(|bg| contrast(c, *bg) >= ratio);
    if passes(foreground) {
        return foreground;
    }
    // The target that keeps the larger minimum contrast; white on a tie, as
    // the stable sort in model.ts does.
    let target = if worst(INK_DARK, backgrounds) > worst(Color32::WHITE, backgrounds) {
        INK_DARK
    } else {
        Color32::WHITE
    };
    (1..=100)
        .map(|step| mix(foreground, target, f64::from(step) / 100.0))
        .find(|c| passes(*c))
        .unwrap_or(target)
}

/// `color` as dark or as light as it takes to read on `backgrounds`, in its
/// own hue: a role stays the red or the green it is.
fn readable_hue(color: Color32, backgrounds: &[Color32], ratio: f64) -> Color32 {
    let reads = |c: &Color32| worst(*c, backgrounds) >= ratio;
    if reads(&color) {
        return color;
    }
    let (h, s, l) = to_hsl(color);
    let darker = worst(INK_DARK, backgrounds) > worst(Color32::WHITE, backgrounds);
    let end = if darker { 0.0 } else { 1.0 };
    (1..=50)
        .map(|step| hsl(h, s, l + (end - l) * f64::from(step) / 50.0))
        .find(reads)
        .unwrap_or_else(|| ensure_contrast(color, backgrounds, ratio))
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> Color32 {
    let k = |n: f64| (n + hue / 30.0) % 12.0;
    let a = saturation * lightness.min(1.0 - lightness);
    let ch = |n: f64| {
        let v = lightness - a * (k(n) - 3.0).min(9.0 - k(n)).clamp(-1.0, 1.0);
        (v * 255.0).round() as u8
    };
    Color32::from_rgb(ch(0.0), ch(8.0), ch(4.0))
}

/// Hue (degrees), saturation and lightness, as model.ts `toHsl`.
fn to_hsl(c: Color32) -> (f64, f64, f64) {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| f64::from(v) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let sector = if max == r {
        ((g - b) / d + 6.0) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (sector * 60.0, d / (1.0 - (2.0 * l - 1.0).abs()), l)
}

/// The on-air coral, unless the accent shares its hue (Ristretto's salmon):
/// then Live turns 22° past the accent, away from it (model.ts
/// `liveApartFrom`), so an unread count or a primary button never reads as
/// Live.
fn live_apart_from(coral: Color32, accent: Color32) -> Color32 {
    let (ah, as_, _) = to_hsl(accent);
    let (kh, ks, kl) = to_hsl(coral);
    let apart = (ah - kh + 540.0) % 360.0 - 180.0;
    if as_ < 0.3 || apart.abs() >= 15.0 {
        return coral;
    }
    let turn = if apart > 0.0 { -22.0 } else { 22.0 };
    hsl((ah + turn + 360.0).round() % 360.0, ks, kl)
}

/// Where `text` and `muted` sit: on the page's areas, and on the sidebars
/// too unless those have their own (model.ts `textAreas`).
fn text_areas(d: &Definition) -> Vec<Color32> {
    let mut areas = d.page_stops();
    areas.push(d.colors.surface);
    if d.colors.sidebars.is_none() {
        areas.extend(sidebar_areas(d));
    }
    areas
}

/// Where the sidebars' own text sits.
fn sidebar_areas(d: &Definition) -> Vec<Color32> {
    let mut areas = d.sidebar_stops();
    areas.push(d.colors.rail);
    areas
}

/// Steps in which [`fix_contrast`] takes a gradient back to its first colour.
const PULLS: u32 = 20;

/// Raises the contrast as [`raise_contrast`] does. Where no text colour reads
/// on all of a gradient, its second colour moves towards the first, no
/// further than it has to (model.ts `fixContrast`).
fn fix_contrast(definition: Definition, floors: Floors) -> Definition {
    let mut fixed = raise_contrast(definition.clone(), floors);
    // With the accent as it is raised: the end of the way reads.
    let c = fixed.colors;
    // The accent's ink is its own; the page and the sidebars share their text.
    let accent_only = Gradients {
        background: None,
        sidebar: None,
        ..definition.gradients
    };
    let areas_only = Gradients {
        accent: None,
        ..definition.gradients
    };
    for pulled in [accent_only, areas_only] {
        if !pulled.any() {
            continue;
        }
        let start = fixed.gradients;
        let mut issues = contrast_issues(&fixed).len();
        for step in 1..=PULLS {
            if issues == 0 {
                break;
            }
            let share = f64::from(step) / f64::from(PULLS);
            let pull = |now: Option<Gradient>, moves: Option<Gradient>, from| {
                now.map(|g| Gradient {
                    to: if moves.is_some() {
                        mix(g.to, from, share)
                    } else {
                        g.to
                    },
                    ..g
                })
            };
            let next = raise_contrast(
                Definition {
                    gradients: Gradients {
                        background: pull(start.background, pulled.background, c.background),
                        sidebar: pull(start.sidebar, pulled.sidebar, c.panel),
                        accent: pull(start.accent, pulled.accent, c.accent),
                    },
                    ..definition.clone()
                },
                floors,
            );
            let left = contrast_issues(&next).len();
            if left < issues {
                (fixed, issues) = (next, left);
            }
        }
    }
    fixed
}

/// Raises text and secondary text to `floors`, in a high-contrast theme the
/// borders too, and the accent where no ink reads on it.
fn raise_contrast(mut definition: Definition, floors: Floors) -> Definition {
    let (areas, sidebars) = (text_areas(&definition), sidebar_areas(&definition));
    let c = &mut definition.colors;
    c.text = ensure_contrast(c.text, &areas, floors.text);
    c.muted = ensure_contrast(c.muted, &areas, floors.text);
    if let Some(ink) = &mut c.sidebars {
        ink.text = ensure_contrast(ink.text, &sidebars, floors.text);
        ink.muted = ensure_contrast(ink.muted, &sidebars, floors.text);
    }
    if floors == HIGH {
        c.border = ensure_contrast(c.border, &areas, floors.edge);
    }
    c.accent = readable_fill(c.accent, floors.text);
    definition
}

/// `fixContrast` of theme/model.ts, for the theme editor's "Kontraste
/// verbessern" and the gallery swatches.
pub fn fixed(definition: Definition) -> Definition {
    let floors = definition.floors();
    fix_contrast(definition, floors)
}

/// `color` 40° further round the wheel (model.ts `SECOND_HUE`).
fn turned(color: Color32) -> Color32 {
    let (h, s, l) = to_hsl(color);
    hsl((h + 40.0) % 360.0, s, l)
}

/// What a gradient starts as in the theme editor (model.ts `firstGradient`):
/// a tint of the accent, or the accent turned a little.
pub fn first_gradient(colors: &BaseColors, area: Area) -> Gradient {
    let tint = |from| Gradient {
        to: mix(from, colors.accent, 0.2),
        angle: Angle::Down,
    };
    match area {
        Area::Background => tint(colors.background),
        Area::Sidebar => tint(colors.panel),
        Area::Accent => Gradient {
            to: turned(colors.accent),
            angle: Angle::Right,
        },
    }
}

/// Whether a theme may be saved (model.ts `canSave`): one with a gradient
/// only while everything on it can be read. A flat one is only warned about.
pub fn can_save(definition: &Definition) -> bool {
    !definition.gradients.any() || contrast_issues(definition).is_empty()
}

/// `randomColors` of theme/model.ts: `definition` with eight new colours
/// that pass the contrast check, drawn by `dice` (each from 0 up to 1).
/// Mode, style and name stay; sidebar text of its own starts from the new
/// text again, and a gradient ends a little further round the wheel.
pub fn random_colors(definition: Definition, dice: [f64; 5]) -> Definition {
    let [hue, saturation, turn, accent_s, accent_l] = dice;
    let between = |from: f64, to: f64, at: f64| from + (to - from) * at;
    let (hue, saturation) = (360.0 * hue, between(0.08, 0.35, saturation));
    let tone = |lightness| hsl(hue, saturation, lightness);
    // background, panel, surface, rail, text, muted, border; then the
    // accent's saturation and lightness.
    let ([bg, panel, surface, rail, text, muted, border], accent_s, accent_l) =
        match definition.mode {
            Mode::Dark => (
                [0.12, 0.09, 0.19, 0.06, 0.91, 0.71, 0.27],
                between(0.55, 0.9, accent_s),
                between(0.6, 0.72, accent_l),
            ),
            Mode::Light => (
                [0.96, 0.92, 0.88, 0.85, 0.15, 0.36, 0.79],
                between(0.6, 0.9, accent_s),
                between(0.36, 0.5, accent_l),
            ),
        };
    let (text, muted) = (tone(text), tone(muted));
    let (bg, panel) = (tone(bg), tone(panel));
    let accent = hsl(
        (hue + between(60.0, 300.0, turn)) % 360.0,
        accent_s,
        accent_l,
    );
    let turned = |gradient: Option<Gradient>, from| {
        gradient.map(|g| Gradient {
            to: turned(from),
            ..g
        })
    };
    fixed(Definition {
        gradients: Gradients {
            background: turned(definition.gradients.background, bg),
            sidebar: turned(definition.gradients.sidebar, panel),
            accent: turned(definition.gradients.accent, accent),
        },
        colors: BaseColors {
            background: bg,
            panel,
            surface: tone(surface),
            rail: tone(rail),
            text,
            muted,
            accent,
            border: tone(border),
            sidebars: definition
                .colors
                .sidebars
                .map(|_| SidebarInk { text, muted }),
        },
        ..definition
    })
}

/// `contrastIssues` of theme/model.ts: what the theme editor warns about,
/// computed from the colours as entered.
pub fn contrast_issues(definition: &Definition) -> Vec<&'static str> {
    use gelabber_i18n::app as texts;
    let c = definition.colors;
    let fails = |color: Color32, backgrounds: &[Color32], ratio: f64| {
        backgrounds.iter().any(|bg| contrast(color, *bg) < ratio)
    };
    let areas = text_areas(definition);
    let mut issues = Vec::new();
    if fails(c.text, &areas, 4.5) {
        issues.push(texts::theme_issue_text());
    }
    if fails(c.muted, &areas, 4.5) {
        issues.push(texts::theme_issue_muted());
    }
    if let Some(ink) = c.sidebars {
        let areas = sidebar_areas(definition);
        if fails(ink.text, &areas, 4.5) {
            issues.push(texts::theme_issue_sidebar_text());
        }
        if fails(ink.muted, &areas, 4.5) {
            issues.push(texts::theme_issue_sidebar_muted());
        }
    }
    let accent = definition.accent_stops();
    if fails(readable_ink(&accent), &accent, 4.5) {
        issues.push(texts::theme_issue_accent_ink());
    }
    let palettes: Vec<(Vec<Color32>, Colors)> = [
        Some(definition.page_palette()),
        definition.sidebar_palette(),
    ]
    .into_iter()
    .flatten()
    .map(|palette| {
        let mut areas = palette.page_stops();
        areas.extend(palette.sidebar_stops());
        areas.push(palette.colors.surface);
        (
            areas,
            Theme::of_palette(palette, Saturation::Full, Layer::Page).c,
        )
    })
    .collect();
    if palettes
        .iter()
        .any(|(areas, c)| fails(c.accent_text, &[&areas[..], &[c.selected]].concat(), 4.5))
    {
        issues.push(texts::theme_issue_accent_text());
    }
    if palettes
        .iter()
        .any(|(areas, c)| fails(c.border_strong, &[&areas[..], &[c.elevated]].concat(), 3.0))
    {
        issues.push(texts::theme_issue_border());
    }
    issues
}

/// Gaps: 4, 8, 12, 16, 24 and 32. The three others are what screens still
/// use; each goes with its last use.
pub mod space {
    pub const S1: f32 = 4.0;
    pub const S1_5: f32 = 6.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;
    pub const S8: f32 = 32.0;
    pub const S10: f32 = 40.0;
}

/// `--lr-control-*` heights (desktop: fine pointer).
pub mod control {
    pub const XS: f32 = 28.0;
    /// Every button on what floats.
    pub const FLOAT: f32 = 30.0;
    /// Every field on what floats.
    pub const FLOAT_FIELD: f32 = 32.0;
    pub const SM: f32 = 32.0;
    pub const MD: f32 = 36.0;
    /// Large buttons (`.ui-button--lg`).
    pub const LG: f32 = 44.0;
}

/// Shell geometry from index.css.
pub mod layout {
    pub const DOCK_HEIGHT: f32 = 56.0;

    /// Row heights and gaps of the server rail, the channel list and the
    /// member list in one step of "Abstände" (GEL-236; `html[data-density]`).
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct ListSizes {
        /// `--lr-rail-gap`: between two tiles of the rail.
        pub rail_gap: f32,
        /// `--lr-list-row`: a channel, a category or a heading.
        pub row: f32,
        /// `--lr-list-row-gap`: under a channel or a member.
        pub row_gap: f32,
        /// `--lr-list-person`: someone in a voice channel.
        pub person: f32,
        /// `--lr-list-member`: at least, with `member_pad` above and below.
        pub member: f32,
        /// `--lr-list-member-pad`.
        pub member_pad: f32,
        /// `--lr-list-group-gap`: above a heading of the member list.
        pub group_gap: f32,
    }

    pub const COMPACT: ListSizes = ListSizes {
        rail_gap: 12.0,
        row: 30.0,
        row_gap: 0.0,
        person: 24.0,
        member: 38.0,
        member_pad: 2.0,
        group_gap: 12.0,
    };
    pub const COMFORTABLE: ListSizes = ListSizes {
        rail_gap: 16.0,
        row: 34.0,
        row_gap: 2.0,
        person: 28.0,
        member: 42.0,
        member_pad: 4.0,
        group_gap: 16.0,
    };
    pub const SPACIOUS: ListSizes = ListSizes {
        rail_gap: 20.0,
        row: 38.0,
        row_gap: 4.0,
        person: 32.0,
        member: 46.0,
        member_pad: 6.0,
        group_gap: 20.0,
    };
}

/// How long movements take, in seconds, and the press scale. What moves
/// goes through [`crate::widgets::motion`].
pub mod motion {
    /// An answer to the hand: pressing, a colour that goes back.
    pub const FEEDBACK: f32 = 0.100;
    /// A menu, a category, a new message, another order.
    pub const SMALL: f32 = 0.150;
    pub const SMALL_EXIT: f32 = 0.100;
    /// A dialog, a sidebar, the call bar, a notice.
    pub const PANEL: f32 = 0.180;
    pub const PANEL_EXIT: f32 = 0.130;
    /// The stage, a jump to a message.
    pub const STAGE: f32 = 0.240;
    pub const STAGE_EXIT: f32 = 0.170;
    /// A menu and a dialog: from their origin, and gone.
    pub const OPEN: f32 = 0.120;
    pub const CLOSE: f32 = 0.080;
    /// What a shortcut opens to type into: never in the way of the keys.
    pub const KEYBOARD: f32 = 0.080;
    /// The speaking ring: on, waits through a pause, off.
    pub const VOICE: f32 = 0.080;
    pub const HOLD: f32 = 0.200;
    pub const VOICE_EXIT: f32 = 0.250;
    /// Another theme fades in over the app, and on the piece of chat that
    /// shows it before it is chosen.
    pub const THEME: f32 = 0.200;
    pub const LOOK: f32 = 0.120;
    pub const PRESS_SCALE: f32 = 0.97;

    /// How long an animation of `seconds` takes: no time under reduced
    /// motion, so it is at its end at once (the web's `--lr-dur-…: 0ms`).
    pub fn time(ctx: &egui::Context, seconds: f32) -> f32 {
        if reduced(ctx) { 0.0 } else { seconds }
    }

    /// The size of a button while it is held (`--lr-press-scale`).
    pub fn press_scale(ctx: &egui::Context) -> f32 {
        if reduced(ctx) { 1.0 } else { PRESS_SCALE }
    }

    /// Whether animations stand still (GEL-252). Every one asks this or
    /// [`time`]: "Bewegung reduzieren" stops them all.
    pub fn reduced(ctx: &egui::Context) -> bool {
        crate::screens::settings::prefs::motion(ctx).reduced(ctx)
    }

    /// Whether GIFs and animated pictures play on their own (GEL-244): not
    /// with the account's switch off, nor under reduced motion.
    pub fn autoplay(ctx: &egui::Context) -> bool {
        crate::screens::settings::messages::shown(ctx).autoplay_gifs && !reduced(ctx)
    }
}

/// A name's colour in a theme ([`Theme::name_fill`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameFill {
    Solid(Color32),
    /// From the left edge of the name to its right edge.
    Gradient(Color32, Color32),
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn h(c: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }

    /// What this app derives in its own way: rows under the pointer and
    /// chosen ones, and the texts that are measured on them; the field
    /// someone writes in; radii; the colours of names. The web follows.
    fn is_own(token: &str) -> bool {
        let name = token.trim_start_matches("--lr-");
        const OWN: [&str; 9] = [
            "accent-text",
            "elevated",
            "field-border-focus",
            "field-radius",
            "focus",
            "hover",
            "muted",
            "selected",
            "subtle",
        ];
        OWN.contains(&name) || name.starts_with("radius") || name.ends_with("-name")
    }

    /// The `--lr-*` tokens of `theme` that web/src/theme/tokens.test.mjs
    /// writes to tokens.fixture.json and that are not [`is_own`].
    fn css_tokens(t: &Theme) -> BTreeMap<String, String> {
        let c = &t.c;
        let mut out: BTreeMap<String, String> = [
            ("accent", h(c.accent)),
            ("accent-ink", h(c.accent_ink)),
            ("bg", h(c.bg)),
            ("border", h(c.border)),
            ("border-strong", h(c.border_strong)),
            ("danger", h(c.danger)),
            ("danger-bg", h(c.danger_bg)),
            ("live", h(c.live)),
            ("live-text", h(c.live_text)),
            ("on-danger", h(c.on_danger)),
            ("on-live", h(c.on_live)),
            ("online", h(c.online)),
            ("online-text", h(c.online_text)),
            ("panel", h(c.panel)),
            ("rail", h(c.rail)),
            ("surface", h(c.surface)),
            ("text", h(c.text)),
            ("warning", h(c.warning)),
            ("code-keyword", h(c.code.keyword)),
            ("code-string", h(c.code.string)),
            ("code-comment", h(c.code.comment)),
            ("code-number", h(c.code.number)),
            ("code-function", h(c.code.function)),
            ("code-punctuation", h(c.code.punctuation)),
            ("field-bg", h(t.field.bg)),
            ("field-border", h(t.field.border)),
        ]
        .into_iter()
        .map(|(k, v)| (format!("--lr-{k}"), v))
        .collect();
        for (i, tile) in c.tiles.iter().enumerate() {
            out.insert(format!("--lr-tile-{}", i + 1), h(*tile));
        }
        for role in gelabber_client::RoleColor::PALETTE {
            let color = t.role_color(role).expect("a palette colour");
            out.insert(format!("--lr-role-{}", role.name()), h(color));
        }
        out
    }

    /// The gradients of a theme in the fixture.
    fn gradients_in(web: &serde_json::Value) -> Gradients {
        let gradient = |key: &str| {
            let g = web.get(key)?;
            let rgb = u32::from_str_radix(g["to"].as_str()?.strip_prefix('#')?, 16).ok()?;
            Some(Gradient {
                to: hex(rgb),
                angle: Angle::from_degrees(g["angle"].as_u64()? as u16)?,
            })
        };
        Gradients {
            background: gradient("background"),
            sidebar: gradient("sidebar"),
            accent: gradient("accent"),
        }
    }

    // Every preset derives the web's tokens (#561), and so do themes with a
    // gradient, whose contrast both clients improve alike (GEL-229). The
    // fixture is written by web/src/theme/tokens.test.mjs; see there to
    // update it.
    #[test]
    fn tokens_match_the_web() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../web/src/theme/tokens.fixture.json"))
                .expect("tokens.fixture.json");
        let fixture = fixture.as_object().expect("an object of themes");
        let mut themes = crate::screens::settings::themes::presets();
        for id in ["gradients", "gradients-unreadable"] {
            themes.push(fixed(Definition {
                id: id.into(),
                gradients: gradients_in(&fixture[id]["given"]),
                ..crate::screens::settings::themes::preset("nord")
            }));
        }
        let mut ids: Vec<&str> = themes.iter().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            fixture.keys().map(String::as_str).collect::<Vec<_>>(),
            "the themes"
        );
        let mut compared = Vec::new();
        for preset in themes {
            let web = &fixture[&preset.id];
            assert_eq!(
                preset.gradients,
                gradients_in(&web["gradients"]),
                "{} gradients",
                preset.id
            );
            let base = &web["colors"];
            // The app's own three have surfaces of their own here; what is
            // derived from the web's is compared all the same.
            let mut preset = preset;
            if ["dark", "light", "light-dark-sidebars"].contains(&preset.id.as_str()) {
                let of = |key: &str| {
                    let hex6 = base[key]
                        .as_str()
                        .expect("a colour")
                        .trim_start_matches('#');
                    hex(u32::from_str_radix(hex6, 16).expect("a hex colour"))
                };
                preset.colors = BaseColors {
                    background: of("background"),
                    panel: of("panel"),
                    surface: of("surface"),
                    rail: of("rail"),
                    border: of("border"),
                    ..preset.colors
                };
            }
            let c = preset.colors;
            let ink = c.sidebars;
            for (key, got) in [
                ("sidebarText", ink.map(|i| i.text)),
                ("sidebarMuted", ink.map(|i| i.muted)),
            ] {
                assert_eq!(got.map(h).as_deref(), base[key].as_str(), "{}", preset.id);
            }
            for (key, got) in [
                ("background", c.background),
                ("panel", c.panel),
                ("surface", c.surface),
                ("rail", c.rail),
                ("text", c.text),
                ("muted", c.muted),
                ("accent", c.accent),
                ("border", c.border),
            ] {
                assert_eq!(
                    Some(h(got).as_str()),
                    base[key].as_str().map(str::to_lowercase).as_deref(),
                    "{} colors.{key}",
                    preset.id
                );
            }
            let tokens = |of: &serde_json::Value| -> BTreeMap<String, String> {
                of["tokens"]
                    .as_object()
                    .expect("tokens")
                    .iter()
                    .filter(|(k, _)| !is_own(k))
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                    .collect()
            };
            for saturation in Saturation::ALL {
                let web = match saturation {
                    Saturation::Full => web,
                    // One theme stands for all.
                    _ if web.get("faded").is_none() => continue,
                    faded => &web["faded"][faded.key()],
                };
                let what = format!("{} at {} %", preset.id, saturation.key());
                let theme = Theme::shown(preset.clone(), saturation);
                assert_eq!(css_tokens(&theme), tokens(web), "{what}");
                compared.push((preset.id.clone(), saturation));
                assert_eq!(
                    theme.sidebars.as_deref().map(css_tokens),
                    web.get("sidebars").map(tokens),
                    "{what}: the sidebars"
                );
            }
        }
        for saturation in Saturation::ALL {
            assert!(compared.contains(&("light-dark-sidebars".into(), saturation)));
        }
    }

    fn with_page_gradient(definition: Definition, to: u32) -> Definition {
        let gradients = Gradients {
            background: Some(Gradient {
                to: hex(to),
                angle: Angle::Right,
            }),
            ..definition.gradients
        };
        Definition {
            gradients,
            ..definition
        }
    }

    // Text is measured on both ends and in the middle (web model.test.ts
    // "checks text on both ends and in the middle").
    #[test]
    fn a_gradient_is_checked_on_both_ends_and_in_the_middle() {
        let mut between = with_page_gradient(Definition::light(), 0x00c8c8);
        between.colors.background = hex(0xff8080);
        between.colors.text = hex(0x383838);
        between.colors.muted = hex(0x111111);
        for end in [0xff8080, 0x00c8c8] {
            assert!(contrast(hex(0x383838), hex(end)) >= 4.5);
        }
        assert_eq!(
            contrast_issues(&between),
            [gelabber_i18n::app::theme_issue_text()]
        );
        assert!(!can_save(&between));
        assert!(can_save(&fixed(between)));
        // No ink reads on this accent, so it moves too.
        let mut grey = Definition::dark();
        grey.colors.accent = hex(0x7a7a7a);
        grey.gradients.accent = Some(Gradient {
            to: hex(0x303030),
            angle: Angle::Right,
        });
        assert!(!can_save(&grey) && can_save(&fixed(grey)));
        // A flat theme is only warned about.
        let mut pale = Definition::dark();
        pale.colors.text = hex(0x444444);
        assert!(!contrast_issues(&pale).is_empty() && can_save(&pale));
    }

    // A high-contrast theme keeps a gradient it is given, but draws none.
    #[test]
    fn a_high_contrast_theme_stays_flat() {
        let theme = with_page_gradient(Definition::high_contrast(Mode::Dark), 0xffffff);
        assert_eq!(contrast_issues(&theme), Vec::<&str>::new());
        assert_eq!(
            Theme::from_definition(theme).gradients,
            Gradients::default()
        );
    }

    // Sidebar text counts on the sidebars only, page text on the page only
    // (web model.test.ts "own text colours for the sidebars").
    #[test]
    fn each_text_is_checked_where_it_is_drawn() {
        let theme = Definition::light_dark_sidebars();
        assert!(contrast(theme.colors.text, theme.colors.panel) < 4.5);
        assert_eq!(contrast_issues(&theme), Vec::<&str>::new());
        assert_eq!(fixed(theme.clone()), theme);
        let mut broken = theme.clone();
        broken.colors.sidebars = Some(SidebarInk {
            text: theme.colors.panel,
            muted: theme.colors.panel,
        });
        assert_eq!(
            contrast_issues(&broken),
            [
                gelabber_i18n::app::theme_issue_sidebar_text(),
                gelabber_i18n::app::theme_issue_sidebar_muted(),
            ]
        );
        let fixed = fixed(broken);
        assert_eq!(contrast_issues(&fixed), Vec::<&str>::new());
        assert_eq!(fixed.colors.text, theme.colors.text);
    }

    // "Zufällige Farben" (web model.test.ts "random colours").
    #[test]
    fn random_colours_can_be_read() {
        let mut seed = 1_u32;
        let mut dice = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed) / f64::from(u32::MAX)
        };
        for base in [
            Definition::dark(),
            Definition::light(),
            Definition::light_dark_sidebars(),
        ] {
            for _ in 0..500 {
                let drawn = random_colors(base.clone(), std::array::from_fn(|_| dice()));
                assert_eq!(contrast_issues(&drawn), Vec::<&str>::new(), "{drawn:?}");
                assert_ne!(drawn.colors, base.colors);
                let kept = Definition {
                    colors: base.colors,
                    ..drawn
                };
                assert_eq!(kept, base);
            }
        }
    }

    // What a sidebar opens over the app is drawn like the page, and the
    // page's palette is back after the sidebar.
    #[test]
    fn the_sidebars_palette_ends_with_the_sidebar() {
        let ctx = egui::Context::default();
        set(
            &ctx,
            Theme::from_definition(Definition::light_dark_sidebars()),
        );
        let mut seen = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx().clone();
            let dark = || Theme::of(&ctx).is_dark();
            seen.push(dark());
            in_sidebar(ui, |ui| {
                seen.push(dark());
                assert!(ui.visuals().dark_mode);
                on_page(&ctx, || seen.push(dark()));
                seen.push(dark());
            });
            seen.push(dark());
            assert!(!ui.visuals().dark_mode);
        });
        out.textures_delta.clear();
        assert_eq!(seen[..5], [false, true, false, true, false]);
    }

    // Hints, timestamps and disabled labels read on every surface they sit
    // on, in every preset and in a custom theme with a faint secondary
    // colour (web model.test.ts "meets the contrast targets").
    #[test]
    fn subtle_reads_on_every_surface() {
        let mut all = crate::screens::settings::themes::presets();
        all.push(Definition {
            id: "custom-faint".into(),
            name: "Blass".into(),
            mode: Mode::Dark,
            style: Style::Clear,
            colors: BaseColors {
                background: hex(0x202428),
                panel: hex(0x2a2f34),
                surface: hex(0x353b41),
                rail: hex(0x181b1e),
                text: hex(0xe8e8e8),
                muted: hex(0x50565c),
                accent: hex(0x6aa0e0),
                border: hex(0x3a4046),
                sidebars: None,
            },
            gradients: Gradients::default(),
        });
        for definition in all {
            let c = Theme::from_definition(definition.clone()).c;
            for bg in [c.bg, c.panel, c.surface, c.elevated, c.hover] {
                let ratio = contrast(c.subtle, bg);
                assert!(
                    ratio >= 4.5,
                    "{}: subtle {} on {} is {ratio:.2}",
                    definition.id,
                    h(c.subtle),
                    h(bg)
                );
            }
        }
    }

    // The button hovers themeVariables() derives for the dark default
    // (spec ui-tokens-shell §1.2); tokens_match_the_web has no hovers.
    #[test]
    fn dark_hovers_match_web() {
        let t = Theme::dark();
        assert_eq!(h(t.primary_hover), "#ffc458");
        assert_eq!(h(t.danger_hover), "#9d3532");
    }

    // Live on coral-ish custom surfaces, as model.ts derives it: the fill
    // keeps 3:1 to them and its ink 4.5:1, the text colour reads on them.
    #[test]
    fn live_derives_like_web_for_custom_themes() {
        let mut light = Definition::light();
        light.colors.background = hex(0xf08a70);
        light.colors.panel = hex(0xf29a84);
        light.colors.surface = hex(0xe9806a);
        let c = Theme::from_definition(light).c;
        assert_eq!(
            [c.live, c.on_live, c.live_text].map(h),
            ["#823a1c", "#ffffff", "#542917"]
        );
        let mut dark = Definition::dark();
        dark.colors.background = hex(0xffd0c0);
        dark.colors.panel = hex(0xffc4b0);
        dark.colors.surface = hex(0xffb8a0);
        dark.colors.text = hex(0x111111);
        dark.colors.muted = hex(0x444444);
        let c = Theme::from_definition(dark).c;
        assert_eq!(
            [c.live, c.on_live, c.live_text].map(h),
            ["#ac5642", "#ffffff", "#824335"]
        );
    }

    // web model.test.ts "keeps code readable on a custom theme's panel".
    #[test]
    fn code_reads_on_a_custom_panel() {
        let mut definition = Definition::dark();
        definition.colors.panel = hex(0x8a7f76);
        let theme = Theme::from_definition(definition);
        let c = theme.c.code;
        for color in [
            c.keyword,
            c.string,
            c.comment,
            c.number,
            c.function,
            c.punctuation,
        ] {
            assert!(contrast(color, theme.c.panel) >= 4.5, "{}", h(color));
        }
    }

    // Ristretto's accent is a salmon: Live turns pinker, past it, as in
    // model.ts. No preset's Live shares the accent's hue.
    #[test]
    fn live_keeps_apart_from_the_accent() {
        let c = Theme::from_definition(crate::screens::settings::themes::preset("ristretto")).c;
        assert_eq!(
            [c.live, c.on_live, c.live_text].map(h),
            ["#ff5c74", "#111111", "#ff667c"]
        );
        let hue_apart = |a: Color32, b: Color32| {
            let d = (to_hsl(a).0 - to_hsl(b).0).abs() % 360.0;
            d.min(360.0 - d)
        };
        for preset in crate::screens::settings::themes::presets() {
            let (id, accent) = (preset.id.clone(), preset.colors.accent);
            let c = Theme::from_definition(preset).c;
            assert_ne!(c.live, c.danger_bg);
            // White reads better on the deep coral of the light
            // high-contrast theme.
            if id != "high-contrast-light" {
                assert_eq!(c.on_live, INK_DARK);
            }
            if to_hsl(accent).1 >= 0.3 {
                assert!(hue_apart(c.live, accent) > 15.0, "{}", h(c.live));
            }
        }
    }

    // web model.test.ts "high-contrast presets": 7:1 for text and 4.5:1 for
    // borders on every surface, at every saturation, and copies count too.
    #[test]
    fn high_contrast_themes_keep_their_promise() {
        let ids: Vec<String> = crate::screens::settings::themes::presets()
            .into_iter()
            .filter(Definition::is_high_contrast)
            .map(|preset| preset.id)
            .collect();
        assert_eq!(ids, ["high-contrast-light", "high-contrast-dark"]);
        for (mode, saturation) in [Mode::Light, Mode::Dark]
            .into_iter()
            .flat_map(|mode| Saturation::ALL.map(|saturation| (mode, saturation)))
        {
            let theme = Theme::shown(Definition::high_contrast(mode), saturation);
            let c = &theme.c;
            let surfaces = [c.bg, c.panel, c.surface, c.rail];
            for (name, color, least) in [
                ("text", c.text, 7.0),
                ("muted", c.muted, 7.0),
                ("subtle", c.subtle, 7.0),
                ("accent text", c.accent_text, 7.0),
                ("online text", c.online_text, 7.0),
                ("warning", c.warning, 7.0),
                ("danger", c.danger, 7.0),
                ("live text", c.live_text, 7.0),
                ("border", c.border, 4.5),
                ("strong border", c.border_strong, 4.5),
            ] {
                for bg in surfaces {
                    let ratio = contrast(color, bg);
                    assert!(ratio >= least, "{mode:?} {saturation:?} {name}: {ratio:.2}");
                }
            }
            for (ink, fill) in [
                (c.accent_ink, c.accent),
                (c.on_live, c.live),
                (c.on_danger, c.danger_bg),
            ] {
                assert!(contrast(ink, fill) >= 7.0, "{mode:?} {}", h(fill));
            }
        }
    }

    // GEL-248: every colour of the theme fades, the role colours too, and
    // text stays readable.
    #[test]
    fn saturation_fades_every_colour_and_keeps_text_readable() {
        for preset in crate::screens::settings::themes::presets() {
            let id = preset.id.clone();
            for saturation in Saturation::ALL {
                let c = Theme::shown(preset.clone(), saturation).c;
                for (name, ink, on) in [
                    ("text", c.text, c.surface),
                    ("muted", c.muted, c.surface),
                    ("subtle", c.subtle, c.hover),
                    ("accent", c.accent_ink, c.accent),
                    ("accent text", c.accent_text, c.selected),
                    ("online text", c.online_text, c.surface),
                    ("danger", c.danger, c.surface),
                    ("danger button", c.on_danger, c.danger_bg),
                    ("live", c.on_live, c.live),
                    ("live text", c.live_text, c.surface),
                ] {
                    let ratio = contrast(ink, on);
                    assert!(ratio >= 4.5, "{id} {saturation:?} {name}: {ratio:.2}");
                }
            }
            let c = Theme::shown(preset, Saturation::None).c;
            let grey = |c: Color32| c.r() == c.g() && c.g() == c.b();
            for (name, color) in [
                ("background", c.bg),
                ("accent", c.accent),
                ("online", c.online),
                ("warning", c.warning),
                ("danger", c.danger),
                ("danger button", c.danger_bg),
                ("live", c.live),
                ("code", c.code.keyword),
                ("tile", c.tiles[0]),
            ]
            .into_iter()
            .chain(c.roles.map(|role| ("role", role)))
            {
                assert!(grey(color), "{id} {name}: {}", h(color));
            }
        }
    }

    // index.css `--lr-role-*`: the first six sampled from roles-editor.png,
    // six more and "Keine Farbe" since GEL-323.
    #[test]
    fn role_colours() {
        let dark = Theme::dark();
        assert_eq!(
            gelabber_client::RoleColor::ALL.map(|c| dark.role_color(c).map(h)),
            [
                "#e0a04a", "#6fb3d9", "#85d69b", "#d98fb8", "#b29ae6", "#e08f6f", "#ef8a8a",
                "#d9c95a", "#a8d65e", "#5ccdb8", "#8f9cf2", "#d77fe0", "",
            ]
            .map(|x| (!x.is_empty()).then(|| x.to_owned()))
        );
    }

    // Every role's colour reads as a name in every theme, in the role's own
    // hue, and the dark theme shows it unchanged.
    #[test]
    fn a_name_takes_its_roles_colour_in_every_theme() {
        use gelabber_client::{NamePaint, RoleColor};
        let mut custom = Definition::light();
        custom.colors.background = hex(0xfafafa);
        custom.colors.panel = hex(0xffffff);
        custom.colors.text = hex(0x111111);
        let mut all = crate::screens::settings::themes::presets();
        all.push(custom);
        for definition in all {
            let theme = Theme::from_definition(definition);
            let id = &theme.definition.id;
            for theme in [Some(&theme), theme.raised.as_deref()]
                .into_iter()
                .flatten()
            {
                let c = theme.c;
                assert_eq!(theme.role_name(RoleColor::NoColor), None);
                assert_eq!(theme.name_fill(NamePaint::Plain), None);
                for a in RoleColor::PALETTE {
                    let name = theme.role_name(a).expect("a palette colour");
                    for on in [c.bg, c.panel, c.surface, c.elevated, c.hover] {
                        let ratio = contrast(name, on);
                        assert!(ratio >= 4.5, "{id} {a:?} on {}: {ratio:.2}", h(on));
                    }
                    let turned = (to_hsl(name).0 - to_hsl(c.roles[at(a)]).0).abs();
                    assert!(turned.min(360.0 - turned) < 6.0, "{id} {a:?}: {}", h(name));
                    let solid = Some(NameFill::Solid(name));
                    assert_eq!(theme.name_fill(NamePaint::Own(a)), solid);
                    for b in RoleColor::PALETTE.into_iter().filter(|b| *b != a) {
                        let fill = theme.name_fill(NamePaint::Role {
                            color: a,
                            color2: Some(b),
                        });
                        let to = theme.role_name(b).expect("a palette colour");
                        assert_eq!(fill, Some(NameFill::Gradient(name, to)), "{id}");
                    }
                }
            }
        }
        let dark = Theme::dark();
        for color in RoleColor::PALETTE {
            assert_eq!(dark.role_name(color), dark.role_color(color), "{color:?}");
        }
    }

    fn at(color: gelabber_client::RoleColor) -> usize {
        gelabber_client::RoleColor::PALETTE
            .iter()
            .position(|c| *c == color)
            .expect("a palette colour")
    }

    // What floats is nearer than the content, the content nearer than the
    // sidebars; a row under the pointer and a chosen one show on each.
    #[test]
    fn surfaces_and_rows_stand_apart_in_every_theme() {
        for definition in crate::screens::settings::themes::presets() {
            let theme = Theme::from_definition(definition);
            let id = &theme.definition.id;
            let raised = theme.raised.as_deref().expect("the palette of what floats");
            let c = theme.c;
            let parted = [(c.rail, c.panel), (c.panel, c.bg)]
                .iter()
                .all(|(a, b)| contrast(*a, *b) >= 1.045);
            assert!(parted || c.edge == c.border, "{id}: no line and no step");
            for (what, on, under) in [
                ("hover on the sidebar", c.hover, c.panel),
                ("hover on the page", c.hover, c.bg),
                ("hover in a menu", raised.c.hover, raised.c.elevated),
                ("a choice on the sidebar", c.selected, c.panel),
                ("a choice in a menu", raised.c.selected, raised.c.elevated),
                ("a choice beside hover", c.selected, c.hover),
            ] {
                let ratio = contrast(on, under);
                assert!(ratio >= 1.05, "{id}: {what} {ratio:.3}");
            }
            let edge = contrast(raised.c.rim, raised.c.elevated);
            let line = contrast(raised.c.border, raised.c.elevated);
            assert!(edge >= 1.7 && edge > line, "{id}: {edge:.2} {line:.2}");
            for (ink, on) in [
                (raised.c.muted, raised.c.elevated),
                (raised.c.danger, raised.c.elevated),
                (raised.c.danger, raised.c.selected),
                (c.text, c.selected),
                (c.muted, c.selected),
                (raised.c.text, raised.c.selected),
                (raised.c.muted, raised.c.selected),
            ] {
                assert!(contrast(ink, on) >= 4.5, "{id}: {} on {}", h(ink), h(on));
            }
        }
    }

    // Selected text keeps its own colour on the accent behind it.
    #[test]
    fn selected_text_stays_readable_in_every_theme() {
        for definition in crate::screens::settings::themes::presets() {
            let theme = Theme::from_definition(definition);
            let c = theme.c;
            let selection = crate::style::visuals(&theme).selection;
            assert_eq!(selection.stroke.color, c.text);
            for under in [c.bg, c.panel] {
                let on = under.blend(selection.bg_fill);
                let ratio = contrast(c.text, on);
                assert!(ratio >= 4.5, "{}: {ratio:.2}", theme.definition.id);
            }
        }
    }
}
