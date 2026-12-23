// "Use a different theme on this device" (GEL-220): one theme id kept in this
// browser, which wins over the account's choice until it is switched off. The
// server never hears of it.

import { create } from "zustand";
import { changeTheme } from "./account.ts";
import { type ThemeDocument } from "./model.ts";
import { BUILTIN_THEMES } from "./presets.ts";

export const DEVICE_THEME_KEY = "gelabber.themes.device";

function load(): string | null {
  try {
    return localStorage.getItem(DEVICE_THEME_KEY);
  } catch {
    return null;
  }
}

export const useDeviceTheme = create<{ id: string | null }>(() => ({
  id: load(),
}));

/** Null: this device follows the account again. */
export function setDeviceTheme(id: string | null): void {
  useDeviceTheme.setState({ id });
  try {
    if (id === null) localStorage.removeItem(DEVICE_THEME_KEY);
    else localStorage.setItem(DEVICE_THEME_KEY, id);
  } catch {
    /* Lasts as long as the page then. */
  }
}

/** Another tab of this browser changed it. */
export function reloadDeviceTheme(): void {
  useDeviceTheme.setState({ id: load() });
}

/** This device's own theme, or null while it follows the account: also when
 * the theme is a custom one the account no longer has. */
export function ownThemeId(
  doc: ThemeDocument,
  device: string | null,
): string | null {
  const known =
    device === "system" ||
    [...BUILTIN_THEMES, ...doc.customThemes].some((t) => t.id === device);
  return known ? device : null;
}

/** Applies `id` where this device takes its theme from: here only, or for
 * the whole account. False when it could not be applied. */
export async function chooseTheme(
  id: string,
  doc: ThemeDocument,
): Promise<boolean> {
  if (ownThemeId(doc, useDeviceTheme.getState().id) === null)
    return changeTheme({ kind: "apply", id });
  setDeviceTheme(id);
  return true;
}
