// The filters typed into the search field (GEL-141): `from:anna has:image
// Snacks`. The field's text is the only place they are kept: the filter row
// and the suggestions write into it. The desktop app is held to the same
// cases (searchFilters.cases.json).
import { matching, type MentionMember } from "./mentions.ts";

export const HAS = ["file", "image", "video", "link"] as const;
export type Has = (typeof HAS)[number];
export const DATE_KEYS = ["before", "during", "after"] as const;
export type DateKey = (typeof DATE_KEYS)[number];
export const FILTER_KEYS = ["from", "mentions", "has", ...DATE_KEYS] as const;
export type FilterKey = (typeof FILTER_KEYS)[number];

/** A day of the reader's calendar, `YYYY-MM-DD`. */
type Day = string;

export type Filter =
  | { key: "from" | "mentions"; person: MentionMember }
  | { key: "has"; has: Has }
  | { key: DateKey; day: Day };

type Piece = {
  start: number;
  end: number;
  text: string;
  /** `key:value`, whatever the value says. */
  typed?: { key: FilterKey; value: string };
  /** What it filters by, once the value is one. */
  filter?: Filter;
};

/** What a search looks for; the days are the reader's. */
export type Search = {
  q: string;
  author?: string;
  mentions?: string;
  has: readonly Has[];
  /** From this day on. */
  since?: Day;
  /** Up to this day, without it. */
  until?: Day;
};

const PIECE =
  /(from|mentions|has|before|during|after):("[^"]*"|\S*)|-?"[^"]*"|\S+/gi;

export const isDateKey = (key: FilterKey): key is DateKey =>
  (DATE_KEYS as readonly string[]).includes(key);

function pieces(text: string, people: readonly MentionMember[]): Piece[] {
  return [...text.matchAll(PIECE)].map((match) => {
    const piece: Piece = {
      start: match.index,
      end: match.index + match[0].length,
      text: match[0],
    };
    if (!match[1]) return piece;
    const key = match[1].toLowerCase() as FilterKey;
    const value = match[2]!.replace(/"/g, "");
    return {
      ...piece,
      typed: { key, value },
      filter: read(key, value, people),
    };
  });
}

function read(
  key: FilterKey,
  value: string,
  people: readonly MentionMember[],
): Filter | undefined {
  if (key === "from" || key === "mentions") {
    const person = personCalled(value, people);
    return person && { key, person };
  }
  if (key === "has") {
    const has = HAS.find((one) => one === value.toLowerCase());
    return has && { key, has };
  }
  const day = dayOf(value);
  return day === undefined ? undefined : { key, day };
}

/** By username, else id, else the name when nobody else has it. */
function personCalled(
  value: string,
  people: readonly MentionMember[],
): MentionMember | undefined {
  const called = value.replace(/^@/, "").toLowerCase();
  if (!called) return undefined;
  const named = people.filter((one) => one.name.toLowerCase() === called);
  return (
    people.find((one) => one.username === called) ??
    people.find((one) => one.id === called) ??
    (named.length === 1 ? named[0] : undefined)
  );
}

/** What names `person` in the field: the shortest that reads as them. */
export function personValue(
  person: MentionMember,
  people: readonly MentionMember[],
): string {
  if (person.username) return person.username;
  const name = person.name;
  return !name.includes('"') && personCalled(name, people)?.id === person.id
    ? /\s/.test(name)
      ? `"${name}"`
      : name
    : person.id;
}

const padded = (n: number) => String(n).padStart(2, "0");

export const localDayOf = (date: Date): Day =>
  `${String(date.getFullYear()).padStart(4, "0")}-${padded(date.getMonth() + 1)}-${padded(date.getDate())}`;

/** When the day begins where the reader is. */
export function dayStart(day: Day, plus = 0): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year!, month! - 1, date! + plus);
}

const nextDay = (day: Day) => localDayOf(dayStart(day, 1));

/** `2026-03-01` or `1.3.2026`, when the calendar has that day. */
function dayOf(value: string): Day | undefined {
  const iso = /^(\d{4})-(\d\d)-(\d\d)$/.exec(value);
  const german = /^(\d{1,2})\.(\d{1,2})\.(\d{4})$/.exec(value);
  const day = iso
    ? value
    : german
      ? `${german[3]}-${german[2]!.padStart(2, "0")}-${german[1]!.padStart(2, "0")}`
      : undefined;
  return day &&
    Number(day.slice(0, 4)) >= 1000 &&
    localDayOf(dayStart(day)) === day
    ? day
    : undefined;
}

const later = (a: Day | undefined, b: Day) => (a && a > b ? a : b);
const earlier = (a: Day | undefined, b: Day) => (a && a < b ? a : b);

/** What `text` looks for. A filter that says nothing is left out while it is
 * typed at the end, and is words anywhere else. */
export function readSearch(
  text: string,
  people: readonly MentionMember[],
): Search {
  const words: string[] = [];
  const has = new Set<Has>();
  const search: Search = { q: "", has: [] };
  for (const { text: written, typed, filter, end } of pieces(text, people)) {
    if (!filter) {
      if (!typed || end < text.length) words.push(written);
      continue;
    }
    switch (filter.key) {
      case "from":
        search.author = filter.person.id;
        break;
      case "mentions":
        search.mentions = filter.person.id;
        break;
      case "has":
        has.add(filter.has);
        break;
      case "before":
        search.until = earlier(search.until, filter.day);
        break;
      case "after":
        search.since = later(search.since, nextDay(filter.day));
        break;
      case "during":
        search.since = later(search.since, filter.day);
        search.until = earlier(search.until, nextDay(filter.day));
    }
  }
  return { ...search, q: words.join(" "), has: [...has] };
}

/** The filters `text` has, in its order. */
export function filtersIn(
  text: string,
  people: readonly MentionMember[],
): Filter[] {
  return pieces(text, people).flatMap(({ filter }) => filter ?? []);
}

/** The field's text in two: the filters that stand, shown as marks, and what
 * is typed after them. A filter stands once something follows it. */
export function splitMarks(
  text: string,
  people: readonly MentionMember[],
): { marks: { filter: Filter; text: string }[]; head: string; rest: string } {
  const marks: { filter: Filter; text: string }[] = [];
  let rest = "";
  let from = 0;
  for (const { start, end, text: written, filter } of pieces(text, people)) {
    if (!filter || end === text.length) continue;
    marks.push({ filter, text: written });
    rest += text.slice(from, start);
    from = end + 1;
  }
  rest += text.slice(from);
  return {
    marks,
    head: marks.map((mark) => `${mark.text} `).join(""),
    rest,
  };
}

/** Whether there is anything to ask the server for. */
export function looksFor(search: Search): boolean {
  return Boolean(
    search.q ||
    search.author ||
    search.mentions ||
    search.since ||
    search.until ||
    search.has.length > 0,
  );
}

/** Which typed filters a new `key:value` takes the place of. */
function replaces(
  key: FilterKey,
  value: string,
  old: { key: FilterKey; value: string },
): boolean {
  if (key === "has")
    return old.key === "has" && (!old.value || old.value === value);
  if (key === "during") return isDateKey(old.key);
  return old.key === key || (isDateKey(key) && old.key === "during");
}

/** `text` without the filters `drop` names. */
function without(
  text: string,
  drop: (typed: { key: FilterKey; value: string }) => boolean,
): string {
  return pieces(text, [])
    .filter(({ typed }) => !typed || !drop(typed))
    .map((piece) => piece.text)
    .join(" ");
}

/** `text` with the filter `key` set, at its end. Without a value it is to be
 * typed there. */
export function putFilter(text: string, key: FilterKey, value: string): string {
  const rest = without(text, (old) => replaces(key, value, old));
  return `${rest}${rest ? " " : ""}${key}:${value}${value ? " " : ""}`;
}

export function dropFilters(text: string, keys: readonly FilterKey[]): string {
  return without(text, ({ key }) => keys.includes(key));
}

/** What the suggestions are for: the filter at `caret`, or the word there
 * that may become one. */
export type Asked =
  | { for: "key"; word: string }
  | { for: "value"; key: FilterKey; value: string; done: boolean };

export function askedAt(
  text: string,
  caret: number,
  people: readonly MentionMember[],
): Asked | null {
  if (!text.trim()) return { for: "key", word: "" };
  const piece = pieces(text, people).find(
    ({ start, end }) => start < caret && caret <= end,
  );
  if (!piece) return null;
  if (piece.typed)
    return {
      for: "value",
      ...piece.typed,
      done: piece.filter !== undefined,
    };
  return piece.end === caret && /^\p{L}{2,}$/u.test(piece.text)
    ? { for: "key", word: piece.text.toLowerCase() }
    : null;
}

/** `text` with `key:value` in place of what is typed at `caret`. */
export function pickAt(
  text: string,
  caret: number,
  key: FilterKey,
  value: string,
): string {
  const piece = pieces(text, []).find(
    ({ start, end }) => start < caret && caret <= end,
  );
  const rest = piece
    ? `${text.slice(0, piece.start)}${text.slice(piece.end)}`
    : text;
  return putFilter(rest.trim(), key, value);
}

const PEOPLE_MAX = 8;

/** Those whose name or username has what is typed, best first. */
export function peopleFor(
  value: string,
  people: readonly MentionMember[],
): MentionMember[] {
  const called = value.replace(/^@/, "");
  const named = matching(called, people);
  const others = people.filter(
    (one) =>
      !named.includes(one) && one.username?.startsWith(called.toLowerCase()),
  );
  return [...named, ...others].slice(0, PEOPLE_MAX);
}
