import { create } from "zustand";
import {
  chatPalette,
  sidebarPalette,
  themeVariables,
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

/** The theme on the page as drawn outside the sidebars, for what CSS cannot
 *  decide, such as a contrast. Null until the app has put one there. */
export const useShownTheme = create<{ theme: ThemeDefinition | null }>(() => ({
  theme: null,
}));

/** What a theme's own sidebar text covers: the rail, the lists beside the
 * page and the user panel, with the drawers that hold them on a phone. */
const SIDEBARS =
  ":where(.workspace-drawer, .server-rail, .channel-sidebar, .member-panel, .user-panel)";
/** What opens from a sidebar or stands in it as a card of its own keeps the
 * page's colours. */
const APART = `${SIDEBARS} :where(dialog, .ui-popover, .ui-tooltip, .shell-menu, .profile-card)`;

function rule(selector: string, palette: ThemeDefinition): string {
  const variables = Object.entries(themeVariables(palette)).map(
    ([name, value]) => `${name}:${value}`,
  );
  return `${selector}{${variables.join(";")};color-scheme:${palette.mode};color:var(--lr-text)}`;
}

/** The rules that give the sidebars of `theme` their own colours; empty for
 * a theme that draws them like the rest. */
export function sidebarCss(theme: ThemeDefinition): string {
  const sidebars = sidebarPalette(theme);
  return sidebars
    ? `${rule(SIDEBARS, sidebars)}\n${rule(APART, chatPalette(theme))}`
    : "";
}

let sidebarSheet: CSSStyleSheet | null = null;
function applySidebars(theme: ThemeDefinition): void {
  const css = sidebarCss(theme);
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

/**
 * Shared by the app and startup paint cache; only validated theme tokens
 * enter CSS. A theme tried on in the gallery passes `remember: false`, so a
 * reload never opens with it. `system`: both themes of "System" while it is
 * chosen, so the next first paint can follow the device. `accent`: that of
 * the open server, drawn in place of the theme's own and never remembered.
 */
export function applyDefinition(
  own: ThemeDefinition,
  system: Record<ThemeMode, ThemeDefinition> | false = false,
  {
    remember = true,
    accent = null,
  }: { remember?: boolean; accent?: string | null } = {},
): void {
  if (typeof document === "undefined") return;
  const theme = accent === null ? own : withAccent(own, accent);
  const root = document.documentElement;
  root.classList.toggle("dark", theme.mode === "dark");
  root.dataset.theme = theme.id;
  root.style.colorScheme = theme.mode;
  for (const [name, value] of Object.entries(themeVariables(theme)))
    root.style.setProperty(name, value);
  applySidebars(theme);
  useShownTheme.setState({ theme: chatPalette(theme) });
  // Browser toolbar, Android status bar and task switcher take the page colour.
  // The boot script in index.html sets the same value before the first paint.
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute("content", theme.colors.background);
  if (!remember) return;
  try {
    localStorage.setItem(
      "gelabber.theme.paint",
      JSON.stringify({ theme: own, system }),
    );
  } catch {
    /* Optional first-paint cache. */
  }
}
