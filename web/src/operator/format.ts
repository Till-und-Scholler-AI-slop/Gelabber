// Numbers, sizes and dates of the operator pages, in the interface's
// language (through i18n/format.ts), and the paths they link to.

import { formatNumber, formatRelative } from "../i18n/format.ts";
import { currentLocale, intlLocale } from "../i18n/locale.ts";
import type { MessageReportSnapshot, Place, ReportedServer } from "./types.ts";

const BYTE_UNITS = [
  "byte",
  "kilobyte",
  "megabyte",
  "gigabyte",
  "terabyte",
] as const;

/**
 * A size in decimal units: "6,8 GB" / "6.8 GB", "340 MB". One decimal below
 * ten, none above, so the column stays short.
 */
export function formatBytes(bytes: number): string {
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1000 && unit < BYTE_UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  // 999,6 MB would show as "1.000 MB": that is the next unit.
  if (Math.round(value) >= 1000 && unit < BYTE_UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return formatNumber(value, {
    style: "unit",
    unit: BYTE_UNITS[unit],
    maximumFractionDigits: unit > 0 && value < 10 ? 1 : 0,
    // English's short "byte" has no plural ("0 byte"); the long form does.
    unitDisplay: unit === 0 ? "long" : "short",
  });
}

/** A count: "1.234" / "1,234". */
export function formatCount(count: number): string {
  return formatNumber(count);
}

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/**
 * How long ago (or until when) as words: "vor 5 Minuten", "gestern",
 * "in 3 Tagen". Under a minute is "in dieser Minute" / "this minute".
 */
export function formatWhen(
  value: string | number | Date,
  now: number = Date.now(),
): string {
  const at =
    value instanceof Date ? value.getTime() : new Date(value).getTime();
  const diff = at - now;
  const auto = { numeric: "auto" } as const;
  // Rounded, so an invitation made for 7 days reads "in 7 Tagen" at once;
  // the unit is the first one whose rounded count stays below the next.
  const steps = [
    [MINUTE, 60, "minute"],
    [HOUR, 24, "hour"],
    // Up to 30 days in days: the longest invitation reads "in 30 Tagen".
    [DAY, 31, "day"],
    [30 * DAY, 12, "month"],
  ] as const;
  for (const [size, below, unit] of steps) {
    const count = Math.round(diff / size);
    if (Math.abs(count) < below) return formatRelative(count, unit, auto);
  }
  return formatRelative(Math.round(diff / (365 * DAY)), "year", auto);
}

/** A `datetime-local` value as RFC 3339 in UTC; `null` when empty or not
 * a time. */
export function utcInstant(local: string): string | null {
  if (!local) return null;
  const at = new Date(local);
  return Number.isNaN(at.getTime()) ? null : at.toISOString();
}

/**
 * A language code as the interface names it: "de" is "Deutsch" in German and
 * "German" in English. An unknown code stays as it is.
 */
export function formatLanguage(code: string): string {
  try {
    return (
      new Intl.DisplayNames(intlLocale(currentLocale()), {
        type: "language",
        fallback: "none",
      }).of(code) ?? code
    );
  } catch {
    return code;
  }
}

/** Where a reported message was, to read it in its conversation. */
export function conversationPath(
  snapshot: Pick<MessageReportSnapshot, "message_id" | "server" | "channel">,
): string {
  const m = encodeURIComponent(snapshot.message_id);
  return snapshot.server
    ? `/s/${snapshot.server.id}/c/${snapshot.channel.id}?m=${m}`
    : `/d/${snapshot.channel.id}?m=${m}`;
}

/**
 * Where "Server öffnen" leads from a server's report: the server for a
 * member, else its listing in the directory (found by its name), else
 * nowhere. The directory leaves a blocked server out.
 */
export function reportedServerPath(
  server: Pick<
    ReportedServer,
    "id" | "name" | "member" | "directory" | "blocked"
  >,
): string | null {
  if (server.member) return `/s/${server.id}`;
  if (server.directory === "listed" && !server.blocked)
    return `/discover?q=${encodeURIComponent(server.name)}`;
  return null;
}

/** The server, or its channel, a feedback entry was sent from. */
export function placePath(place: Place): string {
  return place.channel
    ? `/s/${place.server.id}/c/${place.channel.id}`
    : `/s/${place.server.id}`;
}
