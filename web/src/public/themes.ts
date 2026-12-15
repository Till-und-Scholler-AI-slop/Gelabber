// The app's themes as a stylesheet for the public pages, written by
// scripts/public-pages/prerender.mjs: a page without a script follows the
// system's light or dark, and `data-theme` picks any preset for an element
// and what it holds: the whole page (landing/client/theme.ts) or a swatch.

import { mix, themeVariables } from "../theme/model.ts";
import { BUILTIN_THEMES, builtinTheme } from "../theme/presets.ts";

/** What the public pages use of a theme: not Tailwind's names, and not the
 * font, which stays the page's own in every theme. */
const unused = /^(--color-|--font-|--radius-|--lr-role-|--lr-font$)/;

function rules(id: string): string {
  const theme = builtinTheme(id);
  const variables = Object.entries(themeVariables(theme)).filter(
    ([name]) => !unused.test(name),
  );
  const dark = theme.mode === "dark";
  const { background, panel } = theme.colors;
  return [
    `color-scheme:${theme.mode}`,
    // The landing page's ground, a step behind the app's, and what lies
    // raised on it.
    `--page:${dark ? mix(background, "#000000", 0.35) : mix(background, "#ffffff", 0.65)}`,
    `--raised:${dark ? background : panel}`,
    ...variables.map(([name, value]) => `${name}:${value}`),
  ].join(";");
}

export function themesCss(): string {
  return [
    `:root{${rules("dark")}}`,
    `@media (prefers-color-scheme:light){:root:not([data-theme]){${rules("light")}}}`,
    ...BUILTIN_THEMES.map(({ id }) => `[data-theme="${id}"]{${rules(id)}}`),
  ].join("\n");
}
