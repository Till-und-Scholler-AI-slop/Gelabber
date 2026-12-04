// An emoji's name as the tooltip over it in a message (GEL-177): its CLDR
// name in the interface's language, as a short code (":thumbs_up:",
// ":daumen_hoch:"). The names are the picker's (German: emoji-data.json,
// English: emoji-names.en.json), loaded on the first hover over an emoji,
// so nobody who never hovers downloads them.

import { useMemo, useSyncExternalStore } from "react";

import { loadEnglishNames } from "../components/emojiNames.ts";
import { useCurrentLocale, type Locale } from "../i18n/locale.ts";

/** Emoji → label, per language, once loaded. */
const names: Partial<Record<Locale, Map<string, string>>> = {};
const loading: Partial<Record<Locale, Promise<void>>> = {};
const listeners = new Set<() => void>();

function changed() {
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

/** The tooltips for emoji in the interface's language, once its names are
 * loaded: one subscription per message, not one per emoji, since a message
 * can hold thousands of them (GEL-522). */
export function useEmojiTitles(): (emoji: string) => string | undefined {
  const locale = useCurrentLocale();
  const loaded = () => names[locale];
  const map = useSyncExternalStore(subscribe, loaded, loaded);
  return useMemo(() => {
    if (!map) return noTitle;
    const titles = new Map<string, string | undefined>();
    return (emoji: string) => {
      if (titles.has(emoji)) return titles.get(emoji);
      const label = map.get(emoji);
      const title =
        label === undefined ? undefined : shortName(label) || undefined;
      titles.set(emoji, title);
      return title;
    };
  }, [map]);
}

/** No names: for emoji in a hidden spoiler, and before the names load. */
export const noTitle = (): undefined => undefined;

/** Tests: how many subscribers wait for the names. */
export function emojiTitleSubscribersForTests(): number {
  return listeners.size;
}

export function resetEmojiTitlesForTests(): void {
  delete names.de;
  delete names.en;
  delete loading.de;
  delete loading.en;
  changed();
}
