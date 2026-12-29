// Locale-bound formatting, in the interface's language (de-DE or en-GB).
// Every date, time, number and name sort that people read goes through
// here instead of naming a locale itself. Search folding
// (`toLocaleLowerCase()`) stays locale-neutral and does not.

import { translate } from "./catalog.ts";
import { notifications } from "./catalogs/notifications.ts";
import { currentLocale, currentTimeFormat, intlLocale } from "./locale.ts";

type DateInput = Date | number | string;

const cache = new Map<string, unknown>();

/** One formatter per language and options; building them is not cheap. */
function cached<T>(kind: string, options: object | undefined, make: () => T) {
  const key = `${kind}|${currentLocale()}|${JSON.stringify(options ?? {})}`;
  let formatter = cache.get(key) as T | undefined;
  if (!formatter) {
    formatter = make();
    cache.set(key, formatter);
  }
  return formatter;
}

const toDate = (value: DateInput) =>
  value instanceof Date ? value : new Date(value);

/** A date (and, with options asking for it, a time). */
export function formatDate(
  value: DateInput,
  options: Intl.DateTimeFormatOptions = {
    day: "numeric",
    month: "long",
    year: "numeric",
  },
): string {
  const clock = currentTimeFormat();
  // Without an hour among the options, `Intl` ignores the cycle.
  const onClock = clock === "auto" ? options : { ...options, hourCycle: clock };
  const formatter = cached(
    "date",
    onClock,
    () => new Intl.DateTimeFormat(intlLocale(currentLocale()), onClock),
  );
  if (clock !== "h12") return formatter.format(toDate(value));
  // German and British English have two-digit hours, which `Intl` keeps on
  // a 12-hour clock ("02:30 pm"), also with `timeStyle`.
  return formatter
    .formatToParts(toDate(value))
    .map(({ type, value }) =>
      type === "hour" ? value.replace(/^0/, "") : value,
    )
    .join("");
}

/** A time of day, by default hours and minutes. */
export function formatTime(
  value: DateInput,
  options: Intl.DateTimeFormatOptions = { hour: "2-digit", minute: "2-digit" },
): string {
  return formatDate(value, options);
}

/** A day with its time: "05.01.2026, 09:07". */
export function formatDateTime(value: DateInput): string {
  return formatDate(value, { dateStyle: "medium", timeStyle: "short" });
}

/** A time of day within a sentence: "14:30 Uhr", on a 12-hour clock
 * "2:30 PM" ("14:30" and "2:30 pm" in English). */
export function formatOClock(value: DateInput): string {
  const time = formatTime(value);
  return currentTimeFormat() === "h12"
    ? time
    : translate(notifications, "until.time", { time });
}

/** "14:30 Uhr" today, else "Mi., 5. Nov., 14:30 Uhr" ("14:30", "Wed 5 Nov,
 * 14:30" in English). */
export function formatUntil(until: string): string {
  const date = new Date(until);
  const today = new Date();
  const time = formatOClock(date);
  return date.toDateString() === today.toDateString()
    ? time
    : translate(notifications, "until.later", {
        date: formatDate(date, {
          weekday: "short",
          day: "numeric",
          month: "short",
        }),
        time,
      });
}

/** "in 3 Tagen" / "in 3 days", "gestern" / "yesterday" with `numeric: "auto"`. */
export function formatRelative(
  value: number,
  unit: Intl.RelativeTimeFormatUnit,
  options: Intl.RelativeTimeFormatOptions = { numeric: "always" },
): string {
  return cached(
    "relative",
    options,
    () => new Intl.RelativeTimeFormat(intlLocale(currentLocale()), options),
  ).format(value, unit);
}

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function midnight(at: Date): number {
  return new Date(at.getFullYear(), at.getMonth(), at.getDate()).getTime();
}

/** The days from one time to another as people count them: midnights, not
 * 24 hours. Tomorrow evening is one day away already this morning. */
export function daysBetween(from: number, to: number): number {
  return Math.round((midnight(new Date(to)) - midnight(new Date(from))) / DAY);
}

/**
 * How long ago (or until when) as words: "vor 5 Minuten", "gestern",
 * "in 3 Tagen". Under a minute is "in dieser Minute" / "this minute".
 */
export function formatFromNow(
  value: string | number | Date,
  now: number = Date.now(),
): string {
  const at = new Date(value);
  const diff = at.getTime() - now;
  const auto = { numeric: "auto" } as const;
  // Rounded, so an invitation made for 7 days reads "in 7 Tagen" at once;
  // the unit is the first one whose rounded count stays below the next.
  const steps = [
    [diff / MINUTE, 60, "minute"],
    [diff / HOUR, 24, "hour"],
    // Up to 30 days in days: the longest invitation reads "in 30 Tagen".
    [daysBetween(now, at.getTime()), 31, "day"],
    [diff / (30 * DAY), 12, "month"],
  ] as const;
  for (const [exact, below, unit] of steps) {
    const count = Math.round(exact);
    if (Math.abs(count) < below) return formatRelative(count, unit, auto);
  }
  return formatRelative(Math.round(diff / (365 * DAY)), "year", auto);
}

export function formatNumber(
  value: number,
  options?: Intl.NumberFormatOptions,
): string {
  return cached(
    "number",
    options,
    () => new Intl.NumberFormat(intlLocale(currentLocale()), options),
  ).format(value);
}

/** "A, B und C" / "A, B and C". */
export function formatList(items: readonly string[]): string {
  return cached(
    "list",
    undefined,
    () =>
      new Intl.ListFormat(intlLocale(currentLocale()), {
        type: "conjunction",
      }),
  ).format(items);
}

/** Sort order for names people read, as the interface's language sorts. */
export function compareNames(a: string, b: string): number {
  return cached(
    "collator",
    undefined,
    () => new Intl.Collator(intlLocale(currentLocale())),
  ).compare(a, b);
}

const KIB = 1024;
const MIB = 1024 * KIB;
const GIB = 1024 * MIB;

/** A quota or limit: "320 MB", "1 GB", "1,5 GB", "12 KB", whole units
 *  below a gigabyte. */
export function formatWholeBytes(bytes: number): string {
  if (bytes >= GIB)
    return `${formatNumber(bytes / GIB, { maximumFractionDigits: 1, useGrouping: false })} GB`;
  if (bytes >= MIB || bytes === 0)
    return `${formatNumber(Math.round(bytes / MIB), { useGrouping: false })} MB`;
  return `${formatNumber(Math.max(1, Math.round(bytes / KIB)), { useGrouping: false })} KB`;
}
