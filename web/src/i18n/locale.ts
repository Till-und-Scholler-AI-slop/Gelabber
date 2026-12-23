// The language Gelabber itself writes in: German or English. It belongs to
// the account (users.locale); signed out, a device keeps the one it last
// showed. index.html picks it before the first paint, startup.ts hands that
// choice to this store, and the session and the `lc` frame keep it in step.
// Beside it the clock times of day are written on (users.time_format,
// GEL-260), which the session and the `tf` frame keep in step.

import { useSyncExternalStore } from "react";
import { create } from "zustand";

export type Locale = "de" | "en";

export const LOCALES: readonly Locale[] = ["de", "en"];

/** The clock: as the language has it, 12 hours or 24 (`Intl`'s cycles). */
export type TimeFormat = "auto" | "h12" | "h23";

export const TIME_FORMATS: readonly TimeFormat[] = ["auto", "h12", "h23"];

export function isTimeFormat(value: unknown): value is TimeFormat {
  return value === "auto" || value === "h12" || value === "h23";
}

/** Where a device remembers the language it last showed. */
export const LOCALE_STORAGE_KEY = "gelabber.locale";

export function isLocale(value: unknown): value is Locale {
  return value === "de" || value === "en";
}

/**
 * The first preferred language that is German or English; English when
 * none is. index.html runs the same rule before the first paint.
 */
export function detectLocale(languages: readonly string[]): Locale {
  for (const tag of languages) {
    const primary = tag.trim().toLowerCase().split(/[-_]/)[0];
    if (isLocale(primary)) return primary;
  }
  return "en";
}

/** The language and the clock the interface shows right now. */
export const useLocale = create<{ locale: Locale; timeFormat: TimeFormat }>(
  () => ({ locale: "de", timeFormat: "auto" }),
);

export function currentLocale(): Locale {
  return useLocale.getState().locale;
}

export function currentTimeFormat(): TimeFormat {
  return useLocale.getState().timeFormat;
}

/**
 * The language, for components. Another time format renders them again too:
 * what they show may hold a time (src/i18n/format.ts). Unlike
 * `useLocale(selector)`, a server render (renderToStaticMarkup in tests)
 * sees the current language too, not the store's initial one.
 */
export function useCurrentLocale(): Locale {
  return useSyncExternalStore(
    useLocale.subscribe,
    useLocale.getState,
    useLocale.getState,
  ).locale;
}

/** Writes times of day on another clock. */
export function setTimeFormat(timeFormat: TimeFormat): void {
  if (currentTimeFormat() !== timeFormat) useLocale.setState({ timeFormat });
}

/**
 * Shows the interface in `locale`: the store, the document's `lang`, and
 * (unless `persist` is false) this device's memory of it.
 */
export function setLocale(
  locale: Locale,
  { persist = true }: { persist?: boolean } = {},
): void {
  if (useLocale.getState().locale !== locale) useLocale.setState({ locale });
  if (typeof document !== "undefined") document.documentElement.lang = locale;
  if (!persist) return;
  try {
    localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // Blocked storage: the account still carries the language.
  }
}

/** The language this device remembered, if any. */
export function storedLocale(): Locale | null {
  try {
    const stored = localStorage.getItem(LOCALE_STORAGE_KEY);
    return isLocale(stored) ? stored : null;
  } catch {
    return null;
  }
}

/** The BCP 47 tag `Intl` formats a language with. */
export function intlLocale(locale: Locale): "de-DE" | "en-GB" {
  return locale === "en" ? "en-GB" : "de-DE";
}
