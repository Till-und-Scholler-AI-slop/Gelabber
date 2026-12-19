// Emoji by name in a draft (GEL-344): the search behind the `:…`
// suggestions, and what a draft's `:name:` and emoticons are sent as. The
// names are the picker's (emoji-data.json, emoji-names.en.json) as short
// codes, and the common codes of other chat apps (emoji-codes.json). The
// desktop app does the same (desktop/ui/src/screens/chat/emoji_codes.rs).

import { useEffect } from "react";
import { create } from "zustand";

import { inOpenFence } from "../components/composerEnter.ts";
import { loadEnglishNames } from "../components/emojiNames.ts";
import type { Locale } from "../i18n/locale.ts";
import type { ServerEmoji } from "../servers/types.ts";
import codes from "./emoji-codes.json";
import type { EmojiEntry, Glyph } from "./emojiData.ts";
import { shortName } from "./emojiTitles.ts";
import { proseSpans } from "./markdown.ts";
import { BLOCKS_EMOJI_CODE, matching } from "./mentions.ts";
import { parseEmojiToken } from "./serverEmoji.ts";
import type { Typed } from "./typed.ts";

/** How many emoji the list shows. */
export const SUGGESTED_MAX = 8;

type Entry = {
  emoji: string;
  label: Record<Locale, string>;
  /** Its codes and its names in both languages as short codes, and its
   * search words, each between line breaks: "\nfire\nfeuer\n". */
  names: string;
  keywords: string;
  skins: EmojiEntry["skins"];
};

export type EmojiIndex = {
  version: string;
  /** One per emoji, without the variants in a skin tone. */
  entries: Entry[];
  /** Every emoji, the toned ones too. */
  all: readonly string[];
  /** A toned emoji → the one without a tone. */
  baseOf: Map<string, string>;
  /** What `:name:` stands for: a common code, or a name in that language
   * or in English; null where it names more than one emoji. */
  byName: Record<Locale, Map<string, string | null>>;
};

/** "thumbs up" → "thumbs_up". */
const nameOf = (label: string) => shortName(label).slice(1, -1);
const lines = (words: readonly string[]) =>
  `\n${[...new Set(words)].join("\n")}\n`;

async function buildIndex(): Promise<EmojiIndex> {
  const [data, english] = await Promise.all([
    import("./emojiData.ts"),
    loadEnglishNames(),
  ]);
  const codesOf = new Map<string, string[]>();
  const byName: EmojiIndex["byName"] = { de: new Map(), en: new Map() };
  const name = (locale: Locale, word: string, emoji: string) => {
    if (!word) return;
    const names = byName[locale];
    const known = names.get(word);
    names.set(word, known === undefined || known === emoji ? emoji : null);
  };
  for (const [code, emoji] of Object.entries(codes.codes)) {
    codesOf.set(emoji, [...(codesOf.get(emoji) ?? []), code]);
    name("de", code, emoji);
    name("en", code, emoji);
  }
  const namesOf = ({ emoji, label }: Glyph) => {
    const labelEn = english.emoji[emoji]?.[0] ?? label;
    const [de, en] = [nameOf(label), nameOf(labelEn)];
    name("de", de, emoji);
    name("de", en, emoji);
    name("en", en, emoji);
    return { labelEn, de, en };
  };
  const baseOf = new Map<string, string>();
  const entries = data.emojiEntries.map((entry): Entry => {
    const { emoji, label, keywords, skins } = entry;
    const { labelEn, de, en } = namesOf(entry);
    const keywordsEn = english.emoji[emoji]?.[1] ?? [];
    for (const variant of data.variantsOf(entry)) {
      namesOf(variant);
      baseOf.set(variant.emoji, emoji);
    }
    return {
      emoji,
      label: { de: label, en: labelEn },
      names: lines([...(codesOf.get(emoji) ?? []), de, en]),
      keywords: lines([...keywords, ...keywordsEn].map(nameOf)),
      skins,
    };
  });
  return {
    version: data.version,
    entries,
    all: data.allEmoji,
    baseOf,
    byName,
  };
}

type Loaded = { index: EmojiIndex | null; failed: boolean };

const useLoaded = create<Loaded>(() => ({ index: null, failed: false }));
let loading: Promise<EmojiIndex | null> | null = null;

/** Loads the index once; null when it did not load, and the next call tries
 * again. Never rejects. */
export function loadEmojiIndex(): Promise<EmojiIndex | null> {
  if (!loading) {
    useLoaded.setState({ failed: false });
    loading = buildIndex().then(
      (index) => {
        useLoaded.setState({ index });
        return index;
      },
      () => {
        loading = null;
        useLoaded.setState({ failed: true });
        return null;
      },
    );
  }
  return loading;
}

const NOT_WANTED: Loaded = { index: null, failed: false };

/** The index, loaded while `wanted`; `failed` once a load did not go
 * through. */
export function useEmojiIndex(wanted: boolean): Loaded {
  useEffect(() => {
    if (wanted) void loadEmojiIndex();
  }, [wanted]);
  return useLoaded((state) => (wanted ? state : NOT_WANTED));
}

const TWO_LETTERS = /^\p{L}{2}/u;

/** The `:…` being typed at the caret: a colon after a space or at the start
 * of a line, and at least two letters, so "12:30" is none. With `server` the
 * names of a server's own emoji count too, which may start with a digit or
 * an underscore. None in code and after a backslash, where nothing is
 * converted either. */
export function emojiAt(
  text: string,
  caret: number,
  server = false,
): Typed | null {
  const match = /(?:^|[\s(]):([\p{L}\p{N}_]{2,82})$/u.exec(
    text.slice(0, caret),
  );
  if (!match || !(server || TWO_LETTERS.test(match[1]))) return null;
  const start = caret - match[1].length - 1;
  const prose = proseSpans(text).some(
    ([from, to]) => start >= from && start < to,
  );
  if (!prose || inOpenFence(text, caret)) return null;
  return { start, query: match[1] };
}

/** The emoji whose names or search words start with `query`: those in
 * `used`, in any skin tone, first and in its order, then by exact name,
 * start of a name and search word. */
export function searchEmoji(
  index: EmojiIndex,
  query: string,
  used: readonly string[],
  missing: ReadonlySet<string>,
): Entry[] {
  if (!TWO_LETTERS.test(query)) return [];
  const word = `\n${query.toLowerCase()}`;
  const rank = (entry: Entry) => {
    if (entry.names.includes(`${word}\n`)) return 0;
    if (entry.names.includes(word)) return 1;
    return entry.keywords.includes(word) ? 2 : null;
  };
  const order = new Map<string, number>();
  used.forEach((emoji, at) => {
    const base = index.baseOf.get(emoji) ?? emoji;
    if (!order.has(base)) order.set(base, at);
  });
  return index.entries
    .flatMap((entry) => {
      const by = rank(entry);
      if (by === null || missing.has(entry.emoji)) return [];
      const use = order.get(entry.emoji) ?? used.length;
      return [{ entry, use, by }];
    })
    .sort((a, b) => a.use - b.use || a.by - b.by)
    .slice(0, SUGGESTED_MAX)
    .map(({ entry }) => entry);
}

/** The server's own emoji whose name starts with `query`, then those whose
 * name contains it. */
export function searchServerEmoji(
  emoji: readonly ServerEmoji[],
  query: string,
): ServerEmoji[] {
  return matching(query.trim().replaceAll(":", ""), emoji);
}

const NAME = "[\\p{L}\\p{N}_+-]+";
const CODE = new RegExp(`:(${NAME}):`, "uy");
const MAY_CONVERT = new RegExp(`(?:^|[^\\p{L}\\p{N}_:]):${NAME}:`, "u");

/** Whether `text` may hold a `:name:`, which takes the index to tell. */
export function mayHaveEmojiCode(text: string): boolean {
  return MAY_CONVERT.test(text);
}

/** What a picked `emoji` puts into a draft behind `before`: a server's own
 * as `:name:`, with a space where that would be sent as text. */
export function emojiForDraft(emoji: string, before: string): string {
  const own = parseEmojiToken(emoji);
  if (!own) return emoji;
  return `${BLOCKS_EMOJI_CODE.test(before) ? " " : ""}:${own.name}:`;
}

/** A server's own emoji in wire text: the `:name:` inside it is no code. */
const EMOJI_TOKEN = /<:\w{2,32}:[0-9a-f-]{36}>/iy;

const NONE: ReadonlyMap<string, string> = new Map();
const EMOTICONS = Object.entries(codes.emoticons);
const ENDS_EMOTICON = /^(?:$|[\s.,!?])/;

/** `text` as it is sent: every `:name:` that stands for one emoji in
 * `names` becomes it, and with `emoticons` so do ":)" and its like between
 * spaces. `server` holds the server's own emoji by their name in lower case,
 * which come before any other of the same name. Code, links and what a
 * backslash escapes stay as typed. */
export function convertEmoji(
  text: string,
  names: ReadonlyMap<string, string | null> | undefined,
  emoticons: boolean,
  server: ReadonlyMap<string, string> = NONE,
): string {
  if (!names && !emoticons && server.size === 0) return text;
  if (!/[:;<]/.test(text)) return text;
  let out = "";
  let copied = 0;
  for (const [from, to] of proseSpans(text)) {
    let i = from;
    const put = (emoji: string, length: number) => {
      out += text.slice(copied, i) + emoji;
      i += length;
      copied = i;
    };
    while (i < to) {
      const before = text[i - 1] ?? "";
      EMOJI_TOKEN.lastIndex = i;
      const token = EMOJI_TOKEN.exec(text);
      if (token) {
        i += token[0].length;
        continue;
      }
      if (
        text[i] === ":" &&
        (copied === i || !BLOCKS_EMOJI_CODE.test(before))
      ) {
        CODE.lastIndex = i;
        const match = CODE.exec(text);
        const name = match?.[1].toLowerCase() ?? "";
        const emoji = server.get(name) ?? names?.get(name);
        if (match && emoji && i + match[0].length <= to) {
          put(emoji, match[0].length);
          continue;
        }
      }
      const emoticon =
        emoticons && !/\S/.test(before)
          ? EMOTICONS.find(
              ([typed]) =>
                text.startsWith(typed, i) &&
                ENDS_EMOTICON.test(text.slice(i + typed.length)),
            )
          : undefined;
      if (emoticon) put(emoticon[1], emoticon[0].length);
      else i++;
    }
  }
  return out + text.slice(copied);
}
