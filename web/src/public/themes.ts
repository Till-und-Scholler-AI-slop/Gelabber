// The app's themes as a stylesheet for the public pages, written by
// scripts/public-pages/prerender.mjs: a page without a script follows the
// system's light or dark, and `data-theme` picks any preset for an element
// and what it holds: the whole page (landing/client/theme.ts) or a swatch.

import {
  chatPalette,
  mix,
  sidebarPalette,
  themeVariables,
  type ThemeDefinition,
} from "../theme/model.ts";
import { BUILTIN_THEMES, builtinTheme } from "../theme/presets.ts";

/** What the public pages use of a theme: not Tailwind's names, not the
 * colours of roles and code, and not the font, which only the landing page's app takes over (`--app-font`). */
const unused = /^(--color-|--font-|--radius-|--lr-role-|--lr-code-|--lr-font$)/;

function variables(theme: ThemeDefinition): string[] {
  return Object.entries(themeVariables(theme))
    .filter(([name]) => !unused.test(name))
    .map(([name, value]) => `${name}:${value}`);
}

/** A theme's own sidebar text covers the sidebars of the pictured app, which
 * has the page's theme, and of the theme's own swatch, but no other's. */
function sidebarRule(theme: ThemeDefinition): string[] {
  const sidebars = sidebarPalette(theme);
  if (!sidebars) return [];
  const body = [...variables(sidebars), "color:var(--lr-text)"].join(";");
  const own = `[data-theme="${theme.id}"]`;
  return [
    `${own} :is(.ga-rail,.ga-side),.lp-swatch${own} i:first-child{${body}}`,
  ];
}

function rules(id: string): string {
  const theme = chatPalette(builtinTheme(id));
  const font = themeVariables(theme)["--lr-font"];
  const dark = theme.mode === "dark";
  const { background, panel } = theme.colors;
  return [
    `color-scheme:${theme.mode}`,
    // The landing page's ground, a step behind the app's, and what lies
    // raised on it.
    `--page:${dark ? mix(background, "#000000", 0.35) : mix(background, "#ffffff", 0.65)}`,
    `--raised:${dark ? background : panel}`,
    `--app-font:${font}`,
    ...variables(theme),
  ].join(";");
}

export function themesCss(): string {
  return [
    `:root{${rules("dark")}}`,
    `@media (prefers-color-scheme:light){:root:not([data-theme]){${rules("light")}}}`,
    ...BUILTIN_THEMES.flatMap((theme) => [
      `[data-theme="${theme.id}"]{${rules(theme.id)}}`,
      ...sidebarRule(theme),
    ]),
  ].join("\n");
}
