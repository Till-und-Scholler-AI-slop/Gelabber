// The theme in use and choosing another: in the appearance settings, where a
// few show, and among all of them.

import { useSyncExternalStore } from "react";

import { useAccountThemes } from "./account.ts";
import { chooseTheme, ownThemeId, useDeviceTheme } from "./device.ts";
import { changeTheme } from "./account.ts";
import type { ThemeDefinition, ThemeDocument, ThemeMode } from "./model.ts";
import { isHighContrast } from "./model.ts";
import { endThemePreview } from "./preview.ts";
import { BUILTIN_THEMES, themeShown } from "./presets.ts";

const DARK = "(prefers-color-scheme: dark)";
const watchDark = (changed: () => void) => {
  const query = matchMedia(DARK);
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
};

/** One mode's themes: Gelabber's own first, then the account's, the other
 * presets, and high contrast last. */
export function themesOf(
  doc: Pick<ThemeDocument, "customThemes">,
  mode: ThemeMode,
): ThemeDefinition[] {
  const [first, ...rest] = BUILTIN_THEMES.filter(
    (theme) => theme.mode === mode,
  );
  const own = doc.customThemes.filter((theme) => theme.mode === mode);
  return [
    first!,
    ...own.toReversed(),
    ...rest.filter((theme) => !isHighContrast(theme)),
    ...rest.filter(isHighContrast),
  ];
}

export function useThemeChoice() {
  const state = useAccountThemes();
  const device = useDeviceTheme((s) => s.id);
  const systemDark = useSyncExternalStore(
    watchDark,
    () => matchMedia(DARK).matches,
    () => true,
  );
  const { doc } = state;
  // What this device shows: its own theme, else the account's.
  const own = ownThemeId(doc, device);
  const active = own ?? doc.active;
  const followsDevice = active === "system";
  const theme = themeShown(active, doc, systemDark);
  return {
    state,
    own,
    active,
    followsDevice,
    /** The theme on the screen. */
    theme,
    chosen: (id: string) =>
      followsDevice
        ? doc.system.light === id || doc.system.dark === id
        : active === id,
    /** Applies a theme at once. While the device decides between light and
     * dark, it is the one of its mode. */
    take: (next: ThemeDefinition): Promise<boolean> => {
      endThemePreview();
      return followsDevice
        ? changeTheme({
            kind: "system",
            system: { ...doc.system, [next.mode]: next.id },
          })
        : chooseTheme(next.id, doc);
    },
    /** "Hell", "Dunkel" or "System". */
    follow: (mode: ThemeMode | "system"): Promise<boolean> => {
      endThemePreview();
      const next = mode === "system" ? mode : doc.system[mode];
      // The mode in use keeps its theme, also one that "System" has not.
      if (mode === (followsDevice ? "system" : theme.mode))
        return Promise.resolve(true);
      return chooseTheme(next, doc);
    },
  };
}
