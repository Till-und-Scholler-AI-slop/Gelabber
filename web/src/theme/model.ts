import { randomUuid } from "../lib/uuid.ts";
import type { PaletteColor } from "../servers/types.ts";
import { translate } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";

export const COLOR_KEYS = [
  "background",
  "panel",
  "surface",
  "rail",
  "text",
  "muted",
  "accent",
  "border",
] as const;
/** Text on the sidebars in place of `text` and `muted`: both or neither. */
export const SIDEBAR_COLOR_KEYS = ["sidebarText", "sidebarMuted"] as const;
type BaseColors = Record<(typeof COLOR_KEYS)[number], string>;
type SidebarColors = Record<(typeof SIDEBAR_COLOR_KEYS)[number], string>;
export type ThemeColors = BaseColors &
  (SidebarColors | { [key in keyof SidebarColors]?: undefined });
/** The areas whose colour can run into a second one (GEL-229), with the colour
 * each starts from. `sidebar` is the channel list and the member list. */
export const GRADIENT_FROM = {
  background: "background",
  sidebar: "panel",
  accent: "accent",
} as const satisfies Record<string, keyof BaseColors>;
export type GradientKey = keyof typeof GRADIENT_FROM;
export const GRADIENT_KEYS = Object.keys(GRADIENT_FROM) as GradientKey[];
/** In degrees, as CSS counts them: 0 runs upwards, 90 to the right. */
export const GRADIENT_ANGLES = [0, 45, 90, 135, 180] as const;
export type Gradient = {
  to: string;
  angle: (typeof GRADIENT_ANGLES)[number];
};
export type Gradients = { [key in GradientKey]?: Gradient };
export const THEME_STYLES = ["clear", "soft", "terminal"] as const;
export type ThemeStyle = (typeof THEME_STYLES)[number];
export type ThemeMode = "light" | "dark";
export type ThemeDefinition = {
  /** 2 with sidebar colours or gradients, which version 1 does not know. */
  version: 1 | 2;
  id: string;
  name: string;
  mode: ThemeMode;
  style: ThemeStyle;
  colors: ThemeColors;
  /** At least one, or none of them. */
  gradients?: Gradients;
};
/** The theme "System" shows while the device is light and while it is dark. */
export type SystemPair = Record<ThemeMode, string>;
export const DEFAULT_SYSTEM: SystemPair = { light: "light", dark: "dark" };
export type ThemeDocument = {
  version: 2;
  revision: number;
  active: string;
  system: SystemPair;
  /** Whether a server's accent colour replaces the theme's while the account
   * is in it (GEL-232). */
  useServerAccents: boolean;
  customThemes: ThemeDefinition[];
};
export const MAX_THEMES = 50;
export const MAX_IMPORT_BYTES = 64 * 1024;
const object = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === "object" && !Array.isArray(v);
const keysAre = (v: Record<string, unknown>, keys: readonly string[]) =>
  Object.keys(v).length === keys.length &&
  Object.keys(v).every((k) => keys.includes(k));
/** Only `#rrggbb` ever enters CSS. */
export const isColor = (v: unknown): v is string =>
  typeof v === "string" && /^#[\da-f]{6}$/i.test(v);
function isGradients(v: unknown): v is Gradients {
  return (
    object(v) &&
    Object.keys(v).length > 0 &&
    Object.entries(v).every(
      ([key, gradient]) =>
        (GRADIENT_KEYS as string[]).includes(key) &&
        object(gradient) &&
        keysAre(gradient, ["to", "angle"]) &&
        isColor(gradient.to) &&
        (GRADIENT_ANGLES as readonly unknown[]).includes(gradient.angle),
    )
  );
}
export function isTheme(v: unknown): v is ThemeDefinition {
  if (!object(v)) return false;
  const keys = ["version", "id", "name", "mode", "style", "colors"];
  if ("gradients" in v) {
    if (v.version !== 2 || !isGradients(v.gradients)) return false;
    keys.push("gradients");
  }
  if (!keysAre(v, keys)) return false;
  // Version 1 has no sidebar colours; version 2 has both or neither.
  const colorKeys: readonly string[] =
    v.version === 2 && object(v.colors) && "sidebarText" in v.colors
      ? [...COLOR_KEYS, ...SIDEBAR_COLOR_KEYS]
      : COLOR_KEYS;
  return (
    (v.version === 1 || v.version === 2) &&
    typeof v.id === "string" &&
    v.id.length <= 80 &&
    typeof v.name === "string" &&
    v.name.trim().length > 0 &&
    [...v.name].length <= 60 &&
    ![...v.name].some(
      (c) =>
        c.charCodeAt(0) < 32 ||
        (c.charCodeAt(0) >= 127 && c.charCodeAt(0) <= 159),
    ) &&
    (v.mode === "dark" || v.mode === "light") &&
    (THEME_STYLES as readonly unknown[]).includes(v.style) &&
    object(v.colors) &&
    keysAre(v.colors, colorKeys) &&
    colorKeys.every((k) => isColor((v.colors as Record<string, unknown>)[k]))
  );
}
export function isCustomId(id: string): boolean {
  return /^custom-[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$/i.test(
    id,
  );
}
/** The mode of `id`, null for "system" and for a theme that is not there. */
export function modeOf(
  id: string,
  themes: readonly ThemeDefinition[],
): ThemeMode | null {
  return themes.find((theme) => theme.id === id)?.mode ?? null;
}
/** `v` as a document, or null. One of version 1 (an older cache) has neither
 * a System pair nor a choice about server accents and gets the defaults. */
export function parseThemeDocument(
  v: unknown,
  builtins: readonly ThemeDefinition[],
): ThemeDocument | null {
  if (!object(v)) return null;
  const keys = ["version", "revision", "active", "customThemes"];
  if (v.version === 2) keys.push("system", "useServerAccents");
  else if (v.version !== 1) return null;
  if (
    !keysAre(v, keys) ||
    !Number.isSafeInteger(v.revision) ||
    Number(v.revision) < 0 ||
    typeof v.active !== "string" ||
    !Array.isArray(v.customThemes) ||
    v.customThemes.length > MAX_THEMES ||
    !v.customThemes.every((t) => isTheme(t) && isCustomId(t.id))
  )
    return null;
  const useServerAccents = v.version === 1 || v.useServerAccents;
  if (typeof useServerAccents !== "boolean") return null;
  const customThemes = v.customThemes as ThemeDefinition[];
  const all = [...builtins, ...customThemes];
  if (new Set(all.map((t) => t.id)).size !== all.length) return null;
  if (v.active !== "system" && !modeOf(v.active, all)) return null;
  const system = v.version === 1 ? DEFAULT_SYSTEM : v.system;
  if (
    !object(system) ||
    !keysAre(system, ["light", "dark"]) ||
    typeof system.light !== "string" ||
    typeof system.dark !== "string" ||
    modeOf(system.light, all) !== "light" ||
    modeOf(system.dark, all) !== "dark"
  )
    return null;
  return {
    version: 2,
    revision: v.revision as number,
    active: v.active,
    system: { light: system.light, dark: system.dark },
    useServerAccents,
    customThemes,
  };
}
export function importTheme(text: string): ThemeDefinition {
  if (new TextEncoder().encode(text).length > MAX_IMPORT_BYTES)
    throw new Error(translate(themes, "error.fileTooLarge"));
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error(translate(themes, "error.invalidJson"));
  }
  if (!isTheme(parsed))
    throw new Error(translate(themes, "error.invalidFormat"));
  return { ...parsed, id: `custom-${randomUuid()}` };
}
/** Red, green and blue of `#rrggbb`, each 0 to 255. */
const channels = (hex: string): number[] =>
  [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
/** `#rrggbb` of those three, rounded. */
const toHex = (rgb: number[]): string =>
  "#" + rgb.map((n) => Math.round(n).toString(16).padStart(2, "0")).join("");
export function luminance(hex: string): number {
  const rgb = channels(hex)
    .map((n) => n / 255)
    .map((n) => (n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4));
  return rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
}
export function contrast(a: string, b: string): number {
  const x = luminance(a),
    y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}
/** White or near black, whichever reads better on the worst of them. */
export function readableInk(...backgrounds: string[]): string {
  const worst = (ink: string) =>
    Math.min(...backgrounds.map((bg) => contrast(ink, bg)));
  return worst("#ffffff") > worst("#111111") ? "#ffffff" : "#111111";
}
export function mix(a: string, b: string, amount: number): string {
  const to = channels(b);
  return toHex(channels(a).map((n, i) => n * (1 - amount) + to[i] * amount));
}
export function ensureContrast(
  foreground: string,
  backgrounds: string[],
  ratio = 4.5,
): string {
  if (backgrounds.every((bg) => contrast(foreground, bg) >= ratio))
    return foreground;
  const target = ["#ffffff", "#111111"].sort(
    (a, b) =>
      Math.min(...backgrounds.map((bg) => contrast(b, bg))) -
      Math.min(...backgrounds.map((bg) => contrast(a, bg))),
  )[0];
  for (let step = 1; step <= 100; step++) {
    const next = mix(foreground, target, step / 100);
    if (backgrounds.every((bg) => contrast(next, bg) >= ratio)) return next;
  }
  return target;
}
/** How much of the themes' colour this device shows (GEL-248), as stored. */
export const SATURATIONS = [
  { key: "100", factor: 1 },
  { key: "75", factor: 0.75 },
  { key: "50", factor: 0.5 },
  { key: "0", factor: 0 },
] as const;
export type Saturation = (typeof SATURATIONS)[number]["key"];
export function isSaturation(value: unknown): value is Saturation {
  return SATURATIONS.some((step) => step.key === value);
}
/** `hex` with that share of its HSL saturation: hue and lightness stay. */
export function fade(hex: string, saturation: Saturation): string {
  const factor =
    SATURATIONS.find((step) => step.key === saturation)?.factor ?? 1;
  if (factor === 1) return hex;
  const rgb = channels(hex);
  const grey = (Math.max(...rgb) + Math.min(...rgb)) / 2;
  return toHex(rgb.map((n) => grey + (n - grey) * factor));
}
/** A colour on the HSL wheel, as `#rrggbb`. */
export function hsl(
  hue: number,
  saturation: number,
  lightness: number,
): string {
  const k = (n: number) => (n + hue / 30) % 12;
  const a = saturation * Math.min(lightness, 1 - lightness);
  return toHex(
    [0, 8, 4].map(
      (n) =>
        (lightness - a * Math.max(-1, Math.min(k(n) - 3, 9 - k(n), 1))) * 255,
    ),
  );
}
/** Hue (degrees), saturation and lightness of `#rrggbb`. */
export function toHsl(hex: string): { h: number; s: number; l: number } {
  const [r, g, b] = channels(hex).map((n) => n / 255);
  const max = Math.max(r, g, b),
    min = Math.min(r, g, b),
    l = (max + min) / 2,
    d = max - min;
  if (d === 0) return { h: 0, s: 0, l };
  const sector =
    max === r
      ? ((g - b) / d + 6) % 6
      : max === g
        ? (b - r) / d + 2
        : (r - g) / d + 4;
  return { h: sector * 60, s: d / (1 - Math.abs(2 * l - 1)), l };
}
/**
 * The on-air coral, unless the accent shares its hue (Ristretto's salmon):
 * then Live turns 22° past the accent, away from it, so an unread count or
 * a primary button never reads as Live.
 */
export function liveApartFrom(coral: string, accent: string): string {
  const a = toHsl(accent),
    k = toHsl(coral);
  const apart = ((a.h - k.h + 540) % 360) - 180;
  if (a.s < 0.3 || Math.abs(apart) >= 15) return coral;
  return hsl(Math.round(a.h + (apart > 0 ? -22 : 22) + 360) % 360, k.s, k.l);
}
/** Text and icons on `dangerBg`. */
const ON_DANGER = "#ffffff";
// Server tiles without artwork: muted hues that sit quietly next to the
// accent. Dark themes use deep tints, light themes pale ones.
const TILE_HUES = [18, 42, 88, 145, 188, 214, 258, 322];
/** The twelve role colours (index.css `--lr-role-*`), the same in every
 * theme at full saturation. A role without a colour ("none") has no entry. */
export const ROLE_HEX: Readonly<Record<PaletteColor, string>> = {
  amber: "#e0a04a",
  blue: "#6fb3d9",
  green: "#85d69b",
  pink: "#d98fb8",
  violet: "#b29ae6",
  coral: "#e08f6f",
  red: "#ef8a8a",
  yellow: "#d9c95a",
  lime: "#a8d65e",
  teal: "#5ccdb8",
  indigo: "#8f9cf2",
  fuchsia: "#d77fe0",
};
/** Code in messages (GEL-334), by the theme's mode. Every built-in theme
 * takes them as they are; a custom one keeps them readable on its panel. */
const CODE_HEX = {
  dark: {
    keyword: "#c9a8f5",
    string: "#9bd18b",
    comment: "#9fa8ae",
    number: "#f2ab78",
    function: "#82bdf2",
    punctuation: "#b3bcc2",
  },
  light: {
    keyword: "#7a3fb0",
    string: "#2f6b2a",
    comment: "#5f666c",
    number: "#9a4510",
    function: "#1f5fa8",
    punctuation: "#50575d",
  },
};
/** `colors` without those of the sidebars. */
function baseColors(colors: ThemeColors): BaseColors {
  return Object.fromEntries(
    COLOR_KEYS.map((key) => [key, colors[key]]),
  ) as BaseColors;
}
/** `theme` with these gradients, in the version its parts need. */
function withGradients(
  given: ThemeDefinition,
  gradients: Gradients,
): ThemeDefinition {
  const theme = { ...given };
  delete theme.gradients;
  // Always in the same order, so that a draft compares equal.
  const kept = GRADIENT_KEYS.filter((key) => gradients[key]);
  theme.version = theme.colors.sidebarText || kept.length > 0 ? 2 : 1;
  if (kept.length > 0)
    theme.gradients = Object.fromEntries(
      kept.map((key) => [key, gradients[key]]),
    );
  return theme;
}
/** `theme` with `gradient` on one area, or null for its flat colour. */
export function withGradient(
  theme: ThemeDefinition,
  key: GradientKey,
  gradient: Gradient | null,
): ThemeDefinition {
  return withGradients(theme, {
    ...theme.gradients,
    [key]: gradient ?? undefined,
  });
}
/** What a gradient on `key` starts as in the editor: a tint of the accent, or
 * the accent turned a little. */
export function firstGradient(
  { colors }: ThemeDefinition,
  key: GradientKey,
): Gradient {
  if (key !== "accent")
    return {
      to: mix(colors[GRADIENT_FROM[key]], colors.accent, 0.2),
      angle: 180,
    };
  const { h, s, l } = toHsl(colors.accent);
  return { to: hsl((h + SECOND_HUE) % 360, s, l), angle: 90 };
}
/** Degrees between the hues of a gradient made up here. */
const SECOND_HUE = 40;
/** The gradients `theme` draws: a high-contrast one stays flat. */
function gradientsShown(theme: ThemeDefinition): Gradients {
  return theme.gradients && !isHighContrast(theme) ? theme.gradients : {};
}
/** The colours text on an area is checked against: its own, or both ends of
 * its gradient and the middle. */
function stops(theme: ThemeDefinition, key: GradientKey): string[] {
  const from = theme.colors[GRADIENT_FROM[key]];
  const to = gradientsShown(theme)[key]?.to;
  return to ? [from, mix(from, to, 0.5), to] : [from];
}
/**
 * What a theme with its own sidebar text draws outside the sidebars: `panel`
 * and `rail` belong to the sidebars then, so cards, fields and menus take a
 * tone between the page and its surfaces. Any other theme is its own.
 */
export function chatPalette(theme: ThemeDefinition): ThemeDefinition {
  if (!theme.colors.sidebarText) return theme;
  const colors = baseColors(theme.colors);
  const { background, accent } = theme.gradients ?? {};
  return withGradients(
    {
      ...theme,
      colors: {
        ...colors,
        panel: mix(colors.background, colors.surface, 1 / 3),
        rail: mix(colors.background, colors.surface, 2 / 3),
      },
    },
    { background, accent },
  );
}
/**
 * The sidebars (server rail, channel and member list) of a theme with its own
 * sidebar text, as a whole theme on `panel` and `rail`. Null when the
 * sidebars are drawn like the rest.
 */
export function sidebarPalette(theme: ThemeDefinition): ThemeDefinition | null {
  const { sidebarText: text, sidebarMuted: muted, ...colors } = theme.colors;
  if (!text || !muted) return null;
  const { panel, rail, accent } = colors;
  return withGradients(
    {
      ...theme,
      mode: readableInk(panel) === "#ffffff" ? "dark" : "light",
      colors: {
        background: rail,
        panel,
        surface: mix(panel, text, 0.05),
        rail,
        text,
        muted,
        accent,
        border: mix(panel, text, 0.08),
      },
    },
    { sidebar: theme.gradients?.sidebar, accent: theme.gradients?.accent },
  );
}
type Floors = {
  /** Text on what it stands on. */
  text: number;
  /** Borders, dots and fills against what surrounds them. */
  edge: number;
};
const NORMAL: Floors = { text: 4.5, edge: 3 };
const HIGH: Floors = { text: 7, edge: 4.5 };
/**
 * Whether a theme is a high-contrast one (GEL-248), told by its colours, so a
 * copy of such a preset is one too: text at 7:1 and borders at 4.5:1 on every
 * area. Sidebars with their own text have a faint border, so a theme with
 * them is none.
 */
export function isHighContrast(theme: ThemeDefinition): boolean {
  const { background, panel, surface, rail, ...c } = theme.colors;
  return (
    !c.sidebarText &&
    [background, panel, surface, rail].every(
      (area) =>
        contrast(c.text, area) >= HIGH.text &&
        contrast(c.muted, area) >= HIGH.text &&
        contrast(c.border, area) >= HIGH.edge,
    )
  );
}
/** The contrast `theme` keeps at least. */
export function contrastFloors(theme: ThemeDefinition): Floors {
  return isHighContrast(theme) ? HIGH : NORMAL;
}
/** `fill`, moved away from its ink until that reads on it at `ratio`. */
function readableFill(fill: string, ratio: number): string {
  if (contrast(readableInk(fill), fill) >= ratio) return fill;
  const away = readableInk(fill) === "#ffffff" ? "#000000" : "#ffffff";
  for (let step = 1; step < 100; step++) {
    const next = mix(fill, away, step / 100);
    if (contrast(readableInk(next), next) >= ratio) return next;
  }
  return away;
}
/**
 * Every colour the interface derives from a theme's eight editable ones.
 * The accent stays a fill (buttons, switches, markers); text and icons in
 * the accent colour use `accentText`, which is darkened or lightened until
 * it reads on every surface. `given` is what `fadeTheme` made of the theme at
 * the same `saturation`.
 */
export function derivedColors(
  given: ThemeDefinition,
  saturation: Saturation = "100",
) {
  const theme = chatPalette(given);
  const c = theme.colors,
    dark = theme.mode === "dark",
    page = stops(theme, "background"),
    panel = stops(theme, "sidebar");
  const floor = contrastFloors(theme);
  const own = (hex: string) => fade(hex, saturation);
  const elevated = dark
    ? mix(c.panel, c.text, 0.04)
    : mix(c.background, "#ffffff", 0.6);
  // A choice is a band of its own, never the accent: that is for what waits
  // for someone and for the one main action.
  const selected = mix(c.panel, c.text, 0.13);
  const hover = mix(c.panel, c.text, 0.08);
  const online = ensureContrast(
    own(dark ? "#85d69b" : "#287a45"),
    [...page, ...panel, c.surface],
    floor.edge,
  );
  const accentText = ensureContrast(
    c.accent,
    [...page, ...panel, c.surface, selected],
    floor.text,
  );
  const muted = ensureContrast(
    c.muted,
    [...panel, c.surface, hover, selected],
    floor.text,
  );
  // On air: a warm coral, apart from the danger red and the accent. The
  // fill stands out from the surfaces it sits on (3:1) unless that costs
  // its ink 4.5:1; `liveText` is the coral for text and icons.
  const coral = own(liveApartFrom(dark ? "#ff7b5c" : "#db5b24", c.accent));
  const live = readableFill(
    ensureContrast(coral, [...page, ...panel, c.surface], floor.edge),
    floor.text,
  );
  return {
    elevated,
    selected,
    hover,
    muted,
    // Hints, timestamps and disabled labels sit on every surface: fields on
    // the page colour, lists and disabled buttons on `surface`, rows on hover.
    subtle: ensureContrast(
      mix(muted, c.background, 0.25),
      [...page, ...panel, c.surface, elevated, hover],
      floor.text,
    ),
    borderStrong: ensureContrast(
      mix(c.border, c.text, 0.35),
      [...page, ...panel, c.surface, elevated],
      floor.edge,
    ),
    accentInk: readableInk(...stops(theme, "accent")),
    accentText,
    online,
    onlineText: ensureContrast(online, [...panel, c.surface], floor.text),
    // Short texts take it too: a high-contrast theme keeps it at its floor
    // for text.
    warning: ensureContrast(
      own("#d8a657"),
      [...page, ...panel, c.surface],
      floor === HIGH ? floor.text : floor.edge,
    ),
    danger: ensureContrast(
      own(dark ? "#f39b98" : "#a12b29"),
      [...page, ...panel, c.surface],
      floor.text,
    ),
    dangerBg: ensureContrast(
      own(dark ? "#8f302d" : "#b33b38"),
      [ON_DANGER],
      floor.text,
    ),
    live,
    onLive: readableInk(live),
    liveText: ensureContrast(live, [...page, ...panel, c.surface], floor.text),
    roles: Object.fromEntries(
      Object.entries(ROLE_HEX).map(([color, hex]) => [color, own(hex)]),
    ) as Record<PaletteColor, string>,
    // A name takes its role's colour (GEL-321) only where that reads at
    // 4.5:1 on every surface names sit on, rows on hover included; else it
    // keeps the text colour (`null`) and the role shows as a dot.
    roleNames: Object.fromEntries(
      Object.entries(ROLE_HEX).map(([color, hex]) => [
        color,
        [...page, ...panel, c.surface, hover].every(
          (bg) => contrast(own(hex), bg) >= floor.text,
        )
          ? own(hex)
          : null,
      ]),
    ) as Record<PaletteColor, string | null>,
    code: Object.entries(CODE_HEX[theme.mode]).map(
      ([kind, hex]) =>
        [kind, ensureContrast(own(hex), [c.panel], floor.text)] as const,
    ),
    tiles: TILE_HUES.map((hue) => {
      const tile = own(dark ? hsl(hue, 0.3, 0.3) : hsl(hue, 0.45, 0.85));
      for (let step = 0; step <= 100; step += 5) {
        const next = mix(tile, c.background, step / 100);
        if (contrast(c.text, next) >= floor.text) return next;
      }
      return c.background;
    }),
  };
}
/**
 * The colours of what floats over the page: menus, popovers, dialogs, lists,
 * toasts and tooltips. As dark as the sidebars, or as light as the page can
 * be, with one band for a row under the pointer or chosen, and an edge
 * clearly brighter than the lines inside. The desktop app draws the same
 * (desktop/ui/src/theme.rs `Layer::Raised`).
 */
function floatColors(theme: ThemeDefinition, saturation: Saturation) {
  const c = theme.colors,
    dark = theme.mode === "dark",
    floor = contrastFloors(theme);
  const d = derivedColors(theme, saturation);
  const surface = dark ? c.panel : d.elevated;
  const steps = (from: number, to: number) =>
    Array.from({ length: to - from + 1 }, (_, i) => (from + i) / 100);
  // Where the theme's own surface lies too close, a little more of the text.
  const band =
    [c.surface, ...steps(4, 20).map((step) => mix(surface, c.text, step))].find(
      (color) => contrast(color, surface) >= 1.12,
    ) ?? c.surface;
  const edge =
    floor === HIGH
      ? d.borderStrong
      : (steps(14, 60)
          .map((step) => mix(c.border, c.text, step))
          .find((color) => contrast(color, surface) >= (dark ? 2.1 : 1.7)) ??
        d.borderStrong);
  const read = (color: string) =>
    ensureContrast(color, [surface, band], floor.text);
  const muted = read(c.muted);
  return {
    surface,
    band,
    edge,
    muted,
    subtle: read(mix(muted, c.background, 0.25)),
    accentText: read(c.accent),
    danger: read(d.danger),
    onlineText: read(d.onlineText),
    warning: read(d.warning),
  };
}
/** Where a theme's text sits: `text` on the chat's areas, and on the
 * sidebars too unless they have their own. */
function textAreas(theme: ThemeDefinition) {
  const c = theme.colors;
  const chat = [...stops(theme, "background"), c.surface],
    sidebars = [...stops(theme, "sidebar"), c.rail];
  return c.sidebarText ? { chat, sidebars } : { chat: [...chat, ...sidebars] };
}
export function contrastIssues(theme: ThemeDefinition): string[] {
  const c = theme.colors,
    areas = textAreas(theme);
  const fails = (color: string, backgrounds: string[], ratio = 4.5) =>
    backgrounds.some((bg) => contrast(color, bg) < ratio);
  const palettes = [chatPalette(theme), sidebarPalette(theme)]
    .filter((palette) => palette !== null)
    .map((palette) => ({
      areas: [
        ...stops(palette, "background"),
        ...stops(palette, "sidebar"),
        palette.colors.surface,
      ],
      d: derivedColors(palette),
    }));
  const issues = [];
  if (fails(c.text, areas.chat)) issues.push(translate(themes, "issue.text"));
  if (fails(c.muted, areas.chat)) issues.push(translate(themes, "issue.muted"));
  if (areas.sidebars && c.sidebarText && c.sidebarMuted) {
    if (fails(c.sidebarText, areas.sidebars))
      issues.push(translate(themes, "issue.sidebarText"));
    if (fails(c.sidebarMuted, areas.sidebars))
      issues.push(translate(themes, "issue.sidebarMuted"));
  }
  const accent = stops(theme, "accent");
  if (fails(readableInk(...accent), accent))
    issues.push(translate(themes, "issue.accentInk"));
  if (
    palettes.some(({ areas, d }) => fails(d.accentText, [...areas, d.selected]))
  )
    issues.push(translate(themes, "issue.accentText"));
  if (
    palettes.some(({ areas, d }) =>
      fails(d.borderStrong, [...areas, d.elevated], 3),
    )
  )
    issues.push(translate(themes, "issue.border"));
  return issues;
}
/** Whether a theme may be saved: one with a gradient only while everything on
 * it can be read. A flat one is only warned about. */
export function canSave(theme: ThemeDefinition): boolean {
  return !theme.gradients || contrastIssues(theme).length === 0;
}
/** `theme` with a server's accent colour (GEL-232), flat and made readable as
 * `fixContrast` does; the rest of the theme stays as it is. */
export function withAccent(
  theme: ThemeDefinition,
  accent: string,
): ThemeDefinition {
  const readable = readableFill(accent, contrastFloors(theme).text);
  const drawn = { ...theme, colors: { ...theme.colors, accent: readable } };
  return theme.gradients?.accent ? withGradient(drawn, "accent", null) : drawn;
}
/** Steps in which `fixContrast` takes a gradient back to its first colour. */
const PULLS = 20;
/**
 * Raises text and secondary text to `floor`, and in a high-contrast theme the
 * borders. The accent is left alone unless neither dark nor light ink is
 * readable on it: it is a fill, and accent text gets its own derived colour.
 * Where no text colour reads on all of a gradient, its second colour moves
 * towards the first, no further than it has to.
 */
export function fixContrast(
  theme: ThemeDefinition,
  floor = contrastFloors(theme),
): ThemeDefinition {
  let fixed = raiseContrast(theme, floor);
  // With the accent as it is raised: the end of the way reads.
  const { colors } = fixed;
  // The accent's ink is its own; the page and the sidebars share their text.
  for (const keys of [["accent"], ["background", "sidebar"]] as const) {
    if (!keys.some((key) => theme.gradients?.[key])) continue;
    const start = fixed.gradients ?? {};
    let issues = contrastIssues(fixed).length;
    for (let step = 1; step <= PULLS && issues > 0; step++) {
      const pulled: Gradients = { ...start };
      for (const key of keys) {
        const gradient = start[key];
        const from = colors[GRADIENT_FROM[key]];
        if (gradient)
          pulled[key] = {
            ...gradient,
            to: mix(gradient.to, from, step / PULLS),
          };
      }
      const next = raiseContrast({ ...theme, gradients: pulled }, floor);
      const left = contrastIssues(next).length;
      if (left < issues) [fixed, issues] = [next, left];
    }
  }
  return fixed;
}
/** The part of `fixContrast` that leaves the gradients alone. */
function raiseContrast(theme: ThemeDefinition, floor: Floors): ThemeDefinition {
  const colors = { ...theme.colors };
  const areas = textAreas(theme);
  colors.text = ensureContrast(colors.text, areas.chat, floor.text);
  colors.muted = ensureContrast(colors.muted, areas.chat, floor.text);
  if (areas.sidebars && colors.sidebarText && colors.sidebarMuted) {
    colors.sidebarText = ensureContrast(
      colors.sidebarText,
      areas.sidebars,
      floor.text,
    );
    colors.sidebarMuted = ensureContrast(
      colors.sidebarMuted,
      areas.sidebars,
      floor.text,
    );
  }
  if (floor === HIGH)
    colors.border = ensureContrast(colors.border, areas.chat, floor.edge);
  colors.accent = readableFill(colors.accent, floor.text);
  return { ...theme, colors };
}
/** Lightness of each colour by mode, saturation of all but the accent, and
 * the accent's own range of both. The desktop app draws from the same
 * (desktop/ui/src/theme.rs). */
const RANDOM = {
  dark: {
    lightness: {
      background: 0.12,
      panel: 0.09,
      surface: 0.19,
      rail: 0.06,
      text: 0.91,
      muted: 0.71,
      border: 0.27,
    },
    accent: { saturation: [0.55, 0.9], lightness: [0.6, 0.72] },
  },
  light: {
    lightness: {
      background: 0.96,
      panel: 0.92,
      surface: 0.88,
      rail: 0.85,
      text: 0.15,
      muted: 0.36,
      border: 0.79,
    },
    accent: { saturation: [0.6, 0.9], lightness: [0.36, 0.5] },
  },
} as const;
/**
 * `theme` with eight new colours that pass the contrast check: surfaces and
 * text in tones of one hue, the accent in another. Mode, style and name stay;
 * sidebar text of its own starts from the new text again, and a gradient ends
 * a little further round the wheel.
 */
export function randomColors(
  theme: ThemeDefinition,
  random: () => number = Math.random,
): ThemeDefinition {
  const between = ([from, to]: readonly [number, number]) =>
    from + (to - from) * random();
  const { lightness, accent } = RANDOM[theme.mode];
  const hue = between([0, 360]);
  const saturation = between([0.08, 0.35]);
  const tone = (key: keyof typeof lightness) =>
    hsl(hue, saturation, lightness[key]);
  const colors: BaseColors = {
    background: tone("background"),
    panel: tone("panel"),
    surface: tone("surface"),
    rail: tone("rail"),
    text: tone("text"),
    muted: tone("muted"),
    accent: hsl(
      (hue + between([60, 300])) % 360,
      between(accent.saturation),
      between(accent.lightness),
    ),
    border: tone("border"),
  };
  const turned = (key: GradientKey) => {
    const angle = theme.gradients?.[key]?.angle;
    if (angle === undefined) return undefined;
    const { h, s, l } = toHsl(colors[GRADIENT_FROM[key]]);
    return { to: hsl((h + SECOND_HUE) % 360, s, l), angle };
  };
  const next = withGradients(
    { ...theme, colors },
    {
      background: turned("background"),
      sidebar: turned("sidebar"),
      accent: turned("accent"),
    },
  );
  return fixContrast(
    theme.colors.sidebarText ? withSidebarColors(next, true) : next,
  );
}
/**
 * `theme` as this device shows it (GEL-248): its colours with less
 * saturation, then readable again, a high-contrast theme as much as before.
 * The colours the interface derives from them fade in `derivedColors`.
 */
export function fadeTheme(
  theme: ThemeDefinition,
  saturation: Saturation,
): ThemeDefinition {
  if (saturation === "100") return theme;
  const colors = Object.fromEntries(
    Object.entries(theme.colors).map(([key, hex]) => [
      key,
      fade(hex, saturation),
    ]),
  ) as ThemeColors;
  const faded: ThemeDefinition = { ...theme, colors };
  if (theme.gradients)
    faded.gradients = Object.fromEntries(
      Object.entries(theme.gradients).map(([key, gradient]) => [
        key,
        { ...gradient, to: fade(gradient.to, saturation) },
      ]),
    );
  return fixContrast(faded, contrastFloors(theme));
}
/** `theme` with its own sidebar text, starting from its text, or without. */
export function withSidebarColors(
  theme: ThemeDefinition,
  own: boolean,
): ThemeDefinition {
  const colors = baseColors(theme.colors);
  return withGradients(
    {
      ...theme,
      colors: own
        ? { ...colors, sidebarText: colors.text, sidebarMuted: colors.muted }
        : colors,
    },
    theme.gradients ?? {},
  );
}
/** Radius of what floats, and of the fields and buttons in it. */
const FLOAT_RADII: Record<ThemeStyle, [number, number]> = {
  clear: [6, 4],
  soft: [10, 8],
  terminal: [0, 0],
};
const RADII: Record<ThemeStyle, number[]> = {
  clear: [3, 5, 7, 10, 14],
  soft: [6, 8, 12, 16, 20],
  terminal: [1, 2, 2, 2, 3],
};
/** The page's variables; the sidebars of a theme with their own text take
 * those of `sidebarPalette`. `given` is what `fadeTheme` made of the theme at
 * the same `saturation`. */
export function themeVariables(
  given: ThemeDefinition,
  saturation: Saturation = "100",
): Record<string, string> {
  const theme = chatPalette(given);
  const c = theme.colors,
    d = derivedColors(theme, saturation),
    float = floatColors(theme, saturation),
    dark = theme.mode === "dark";
  /** `hex` faded, as `rgb(r g b / alpha)`. */
  const veil = (hex: string, alpha: number) =>
    `rgb(${channels(fade(hex, saturation)).join(" ")} / ${alpha})`;
  // `initial` leaves the flat colour a surface names as its fallback, also
  // inside a page with a gradient of its own.
  const shown = gradientsShown(theme);
  const image = (key: GradientKey) => {
    const gradient = shown[key];
    const from = c[GRADIENT_FROM[key]];
    return gradient
      ? `linear-gradient(${gradient.angle}deg, ${from}, ${gradient.to}) border-box`
      : "initial";
  };
  const [floatRadius, floatControl] = FLOAT_RADII[theme.style];
  const [xs, sm, md, lg, xl] = RADII[theme.style].map((r) => `${r}px`);
  return {
    ...Object.fromEntries(
      d.tiles.map((tile, i) => [`--lr-tile-${i + 1}`, tile]),
    ),
    ...Object.fromEntries(
      Object.entries(d.roles).map(([color, hex]) => [
        `--lr-role-${color}`,
        hex,
      ]),
    ),
    // A coloured name (GEL-321, GEL-82): `-name` is the colour where it
    // reads, `-dot` the dot's display where it does not. Each is `initial`
    // (unset) otherwise, so a declaration holding both ends of a gradient
    // drops unless both read, and the name keeps its own colour.
    ...Object.fromEntries(
      Object.entries(d.roleNames).flatMap(([color, hex]) => [
        [`--lr-role-${color}-name`, hex ?? "initial"],
        [`--lr-role-${color}-dot`, hex ? "initial" : "inline-block"],
      ]),
    ),
    ...Object.fromEntries(
      d.code.map(([kind, hex]) => [`--lr-code-${kind}`, hex]),
    ),
    "--font-sans": "var(--lr-font)",
    // Tailwind's rounded-* utilities follow the theme style too.
    "--radius-xs": "var(--lr-radius-xs)",
    "--radius-sm": "var(--lr-radius-sm)",
    "--radius-md": "var(--lr-radius-sm)",
    "--radius-lg": "var(--lr-radius-sm)",
    "--radius-xl": "var(--lr-radius-md)",
    "--radius-2xl": "var(--lr-radius-xl)",
    "--radius-3xl": "var(--lr-radius-xl)",
    "--lr-bg": c.background,
    "--lr-bg-image": image("background"),
    // Surfaces on the page: nothing of their own over its gradient.
    "--lr-page": shown.background ? "transparent" : "initial",
    "--lr-panel": c.panel,
    "--lr-panel-image": image("sidebar"),
    "--lr-surface": c.surface,
    "--lr-rail": c.rail,
    "--lr-elevated": d.elevated,
    "--lr-text": c.text,
    "--lr-muted": d.muted,
    "--lr-subtle": d.subtle,
    "--lr-border": c.border,
    "--lr-border-strong": d.borderStrong,
    "--lr-accent": c.accent,
    "--lr-accent-image": image("accent"),
    "--lr-accent-ink": d.accentInk,
    "--lr-accent-text": d.accentText,
    "--lr-focus": d.accentText,
    "--lr-hover": d.hover,
    "--lr-selected": d.selected,
    "--lr-online": d.online,
    "--lr-online-text": d.onlineText,
    "--lr-warning": d.warning,
    "--lr-danger": d.danger,
    "--lr-danger-bg": d.dangerBg,
    "--lr-on-danger": ON_DANGER,
    "--lr-live": d.live,
    "--lr-on-live": d.onLive,
    "--lr-live-text": d.liveText,
    "--lr-backdrop": veil("#0b0d0e", dark ? 0.55 : 0.4),
    "--lr-font":
      theme.style === "terminal"
        ? 'ui-monospace, "Cascadia Code", monospace'
        : '"Gelabber Inter", system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
    "--lr-radius-xs": xs,
    "--lr-radius-sm": sm,
    "--lr-radius-md": md,
    "--lr-radius-lg": lg,
    "--lr-radius-xl": xl,
    // Older names, still used across the stylesheets.
    "--lr-radius": md,
    "--lr-radius-small": sm,
    // Every text field (#561, ui.css .ui-field/.ui-field-shell): the panel
    // colour, the 3:1 border, brighter while someone writes (the accent is
    // the keyboard's), the medium radius.
    "--lr-field-bg": c.panel,
    "--lr-field-border": d.borderStrong,
    "--lr-field-border-focus": mix(d.borderStrong, c.text, 0.5),
    "--lr-field-radius": md,
    // What floats takes these in place of the page's own (ui.css).
    "--lr-float": float.surface,
    "--lr-float-band": float.band,
    "--lr-float-edge": float.edge,
    "--lr-float-muted": float.muted,
    "--lr-float-subtle": float.subtle,
    "--lr-float-accent-text": float.accentText,
    "--lr-float-danger": float.danger,
    "--lr-float-online-text": float.onlineText,
    "--lr-float-warning": float.warning,
    "--lr-float-radius": `${floatRadius}px`,
    "--lr-float-control-radius": `${floatControl}px`,
    "--lr-float-shadow": dark
      ? "0 8px 24px rgb(0 0 0 / 0.4)"
      : `0 8px 24px ${veil("#3c2d14", 0.18)}`,
    "--lr-shadow-1": dark
      ? "0 8px 24px rgb(0 0 0 / 0.32)"
      : `0 8px 24px ${veil("#3c2d14", 0.12)}`,
    "--lr-shadow-2": dark
      ? "0 18px 48px rgb(0 0 0 / 0.5)"
      : `0 18px 48px ${veil("#3c2d14", 0.18)}`,
    "--lr-shadow-card":
      theme.style === "soft" ? "0 6px 22px #00000012" : "none",
  };
}
