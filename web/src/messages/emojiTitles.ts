// An emoji's name as the tooltip over it in a message (GEL-177): its CLDR
// name in the interface's language, as a short code (":thumbs_up:",
// ":daumen_hoch:"). The names are the picker's (German: emoji-data.json,
// English: emoji-names.en.json), loaded on the first hover over an emoji,
// so nobody who never hovers downloads them.

import { useSyncExternalStore } from "react";

import { loadEnglishNames } from "../components/emojiNames.ts";
import { useCurrentLocale, type Locale } from "../i18n/locale.ts";

/** Emoji → label, per language, once loaded. */
const names: Partial<Record<Locale, Map<string, string>>> = {};
const loading: Partial<Record<Locale, Promise<void>>> = {};
const listeners = new Set<() => void>();
let version = 0;

function changed() {
  version++;
  for (const listener of listeners) listener();
}

/** "thumbs up" → ":thumbs_up:"; "" when nothing but separators is left. */
export function shortName(label: string): string {
  const words = label
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "_")
    .replace(/^_+|_+$/g, "");
  return words === "" ? "" : `:${words}:`;
}

async function fetchNames(locale: Locale): Promise<Map<string, string>> {
  if (locale === "en") {
    const english = await loadEnglishNames();
    return new Map(
      Object.entries(english.emoji).map(([emoji, [label]]) => [emoji, label]),
    );
  }
  // The picker's data: a lazy chunk, never imported statically here.
  const data = (await import("./emoji-data.json")).default as {
    emoji: { emoji: string; label: string }[];
  };
  return new Map(data.emoji.map((entry) => [entry.emoji, entry.label]));
}

/** Loads the names for `locale` once. A failed load is tried again by the
 * next call. Never rejects. */
export function loadEmojiTitles(locale: Locale): Promise<void> {
  if (names[locale]) return Promise.resolve();
  let pending = loading[locale];
  if (!pending) {
    pending = fetchNames(locale).then(
      (loaded) => {
        names[locale] = loaded;
        changed();
      },
      () => {
        delete loading[locale];
      },
    );
    loading[locale] = pending;
  }
  return pending;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

const snapshot = () => version;

/** The tooltip for `emoji` in the interface's language, once its names are
 * loaded. */
export function useEmojiTitle(emoji: string): string | undefined {
  const locale = useCurrentLocale();
  useSyncExternalStore(subscribe, snapshot, snapshot);
  const label = names[locale]?.get(emoji);
  if (label === undefined) return undefined;
  return shortName(label) || undefined;
}

export function resetEmojiTitlesForTests(): void {
  delete names.de;
  delete names.en;
  delete loading.de;
  delete loading.en;
  changed();
}
