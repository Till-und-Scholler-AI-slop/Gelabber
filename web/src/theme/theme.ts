import { create } from "zustand";
import {
  chatPalette,
  fadeTheme,
  sidebarPalette,
  themeVariables,
  type Saturation,
  withAccent,
  type ThemeDefinition,
  type ThemeMode,
} from "./model.ts";

export type ThemePreference = "light" | "dark" | "system";
export type ResolvedTheme = Exclude<ThemePreference, "system">;

export const THEME_STORAGE_KEY = "gelabber.theme";

type ThemeStorage = Pick<Storage, "getItem" | "setItem">;

export function asThemePreference(value: unknown): ThemePreference {
  return value === "light" || value === "dark" || value === "system"
    ? value
    : "dark";
}

export function loadThemePreference(storage?: ThemeStorage): ThemePreference {
  try {
    const source =
      storage ??
      (typeof localStorage === "undefined" ? undefined : localStorage);
    if (!source) return "dark";
    return asThemePreference(source.getItem(THEME_STORAGE_KEY));
  } catch {
    return "dark";
  }
}

export function saveThemePreference(
  preference: ThemePreference,
  storage?: ThemeStorage,
): void {
  try {
    const target =
      storage ??
      (typeof localStorage === "undefined" ? undefined : localStorage);
    if (!target) return;
    target.setItem(THEME_STORAGE_KEY, preference);
  } catch {
    // Storage can be blocked in private or hardened browser contexts.
  }
}

export function resolveTheme(
  preference: ThemePreference,
  systemDark: boolean,
): ResolvedTheme {
  if (preference === "system") return systemDark ? "dark" : "light";
  return preference;
}

export function applyTheme(
  preference: ThemePreference,
  systemDark = typeof window !== "undefined" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches,
): ResolvedTheme {
  const resolved = resolveTheme(preference, systemDark);
  if (typeof document !== "undefined") {
    document.documentElement.classList.toggle("dark", resolved === "dark");
    document.documentElement.dataset.theme = resolved;
    document.documentElement.style.colorScheme = resolved;
  }
  return resolved;
}

type ThemeState = {
  preference: ThemePreference;
  setPreference: (preference: ThemePreference) => void;
};

export const useTheme = create<ThemeState>((set) => ({
  preference: loadThemePreference(),
  setPreference: (preference) => {
    saveThemePreference(preference);
    applyTheme(preference);
    set({ preference });
  },
}));

export function resetThemeForTests(): void {
  useTheme.setState({ preference: "system" });
}

/** The theme on the page as drawn outside the sidebars, faded to
 *  `saturation`, for what CSS cannot decide, such as a contrast. Null until
 *  the app has put one there. */
export const useShownTheme = create<{
  theme: ThemeDefinition | null;
  saturation: Saturation;
}>(() => ({ theme: null, saturation: "100" }));

/** What a theme's own sidebar text covers: the rail, the lists beside the
 * page and the user panel, with the drawers that hold them on a phone. */
const SIDEBARS =
  ":where(.workspace-drawer, .server-rail, .channel-sidebar, .member-panel, .user-panel)";
/** What opens from a sidebar or stands in it as a card of its own keeps the
 * page's colours. */
const APART = `${SIDEBARS} :where(dialog, .ui-popover, .ui-tooltip, .shell-menu, .profile-card)`;

function rule(
  selector: string,
  palette: ThemeDefinition,
  saturation: Saturation,
): string {
  const variables = Object.entries(themeVariables(palette, saturation)).map(
    ([name, value]) => `${name}:${value}`,
  );
  return `${selector}{${variables.join(";")};color-scheme:${palette.mode};color:var(--lr-text)}`;
}

/** The rules that give the sidebars of `theme`, faded to `saturation`, their
 * own colours; empty for a theme that draws them like the rest. */
export function sidebarCss(
  theme: ThemeDefinition,
  saturation: Saturation = "100",
): string {
  const sidebars = sidebarPalette(theme);
  return sidebars
    ? `${rule(SIDEBARS, sidebars, saturation)}\n${rule(APART, chatPalette(theme), saturation)}`
    : "";
}

let sidebarSheet: CSSStyleSheet | null = null;
function applySidebars(theme: ThemeDefinition, saturation: Saturation): void {
  const css = sidebarCss(theme, saturation);
  if (!sidebarSheet) {
    if (!css) return;
    sidebarSheet = new CSSStyleSheet();
    document.adoptedStyleSheets = [
      ...document.adoptedStyleSheets,
      sidebarSheet,
    ];
  }
  sidebarSheet.replaceSync(css);
}

/** Puts `theme`, already faded to `saturation`, on the page. Shared by the app
 * and the startup paint cache; only validated theme tokens enter CSS. */
export function paintTheme(
  theme: ThemeDefinition,
  saturation: Saturation,
): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.classList.toggle("dark", theme.mode === "dark");
  root.dataset.theme = theme.id;
  root.style.colorScheme = theme.mode;
  for (const [name, value] of Object.entries(themeVariables(theme, saturation)))
    root.style.setProperty(name, value);
  applySidebars(theme, saturation);
  useShownTheme.setState({ theme: chatPalette(theme), saturation });
  // Browser toolbar, Android status bar and task switcher take the page colour.
  // The boot script in index.html sets the same value before the first paint.
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute("content", theme.colors.background);
}

/**
 * Shows `theme` at the device's `saturation`. A theme tried on in the gallery
 * passes `remember: false`, so a reload never opens with it. `system`: both
 * themes of "System" while it is chosen, so the next first paint can follow
 * the device. `accent`: that of the open server, drawn in place of the theme's
 * own and never remembered.
 */
export function applyDefinition(
  theme: ThemeDefinition,
  system: Record<ThemeMode, ThemeDefinition> | false = false,
  {
    remember = true,
    saturation = "100",
    accent = null,
  }: {
    remember?: boolean;
    saturation?: Saturation;
    accent?: string | null;
  } = {},
): void {
  const drawn = accent === null ? theme : withAccent(theme, accent);
  paintTheme(fadeTheme(drawn, saturation), saturation);
  if (!remember) return;
  try {
    const faded = fadeTheme(theme, saturation);
    // Faded already: index.html and offline.html paint these colours as they
    // are.
    localStorage.setItem(
      "gelabber.theme.paint",
      JSON.stringify({
        theme: faded,
        system: system && {
          light: fadeTheme(system.light, saturation),
          dark: fadeTheme(system.dark, saturation),
        },
        saturation,
      }),
    );
  } catch {
    /* Optional first-paint cache. */
  }
}
