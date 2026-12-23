// Runs before React so a valid cached palette is present on the first paint.
import {
  DEFAULT_SYSTEM,
  isTheme,
  type ThemeDefinition,
  type ThemeMode,
} from "./model.ts";
import { applyDefinition, loadThemePreference } from "./theme.ts";
import { builtinTheme, systemThemes } from "./presets.ts";
/** Both themes of "System", or null while another theme is chosen. `true` is
 * the cache from before the pair could be chosen. */
function systemPair(v: unknown): Record<ThemeMode, ThemeDefinition> | null {
  if (v && typeof v === "object" && "light" in v && "dark" in v)
    return isTheme(v.light) && isTheme(v.dark)
      ? { light: v.light, dark: v.dark }
      : null;
  return v === true ? systemThemes(FRESH) : null;
}
const FRESH = { system: DEFAULT_SYSTEM, customThemes: [] };
try {
  const cached: unknown = JSON.parse(
    localStorage.getItem("gelabber.theme.paint") ?? "null",
  );
  if (
    cached &&
    typeof cached === "object" &&
    "theme" in cached &&
    isTheme(cached.theme)
  ) {
    const pair = "system" in cached ? systemPair(cached.system) : null;
    applyDefinition(
      pair
        ? pair[
            matchMedia("(prefers-color-scheme: dark)").matches
              ? "dark"
              : "light"
          ]
        : cached.theme,
      pair ?? false,
    );
  } else if (isTheme(cached)) applyDefinition(cached);
  else {
    const preference = loadThemePreference();
    applyDefinition(
      builtinTheme(
        preference === "system"
          ? matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light"
          : preference,
      ),
    );
  }
} catch {
  applyDefinition(builtinTheme("dark"));
}
