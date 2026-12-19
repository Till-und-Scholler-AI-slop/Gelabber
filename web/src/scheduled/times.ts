// When a message may be scheduled for, in this device's time zone (GEL-96):
// the menu's presets, the limits of the time dialog, and how a time reads.

import type { FieldCode } from "../api/client.ts";
import { formatMoment } from "../components/messageTime.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatTime } from "../i18n/format.ts";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
export const EARLIEST_MS = MINUTE;
export const LATEST_MS = 30 * 24 * HOUR;

export type Preset = { key: "inHour" | "tomorrow" | "monday"; at: Date };

/** In an hour, tomorrow at 9:00 and the next Monday after today at 9:00;
 * on a Sunday that is tomorrow, and stands once. */
export function schedulePresets(now: Date): Preset[] {
  // By calendar day: a day with a clock change has no 24 hours.
  const nineIn = (days: number) =>
    new Date(now.getFullYear(), now.getMonth(), now.getDate() + days, 9);
  const untilMonday = (8 - now.getDay()) % 7 || 7;
  return [
    {
      key: "inHour",
      at: new Date(Math.floor((now.getTime() + HOUR) / MINUTE) * MINUTE),
    },
    { key: "tomorrow", at: nineIn(1) },
    ...(untilMonday === 1
      ? []
      : [{ key: "monday" as const, at: nineIn(untilMonday) }]),
  ];
}

/** Where the time dialog starts: the next full hour at least an hour ahead. */
export function suggestedTime(now: Date): Date {
  const at = new Date(now.getTime() + HOUR);
  // Not with `setMinutes`: the hour that comes twice in autumn would jump
  // back to its first time.
  const past =
    at.getMinutes() * MINUTE + at.getSeconds() * 1000 + at.getMilliseconds();
  return new Date(at.getTime() + (past === 0 ? 0 : HOUR - past));
}

/** The code with which the server refuses the time; null when it takes it.
 * `latest`: how far ahead it may be. */
export function timeProblem(
  at: Date | null,
  now: number,
  latest = LATEST_MS,
): FieldCode | null {
  const ahead = at === null ? 0 : at.getTime() - now;
  if (ahead < EARLIEST_MS) return "too_soon";
  return ahead > latest ? "too_late" : null;
}

/** "Heute, 15:02", "Morgen, 09:00", else "Mo., 21. Dez., 09:00". */
export function formatSendAt(iso: string, now: Date): string {
  const at = new Date(iso);
  const time = formatTime(at);
  const tomorrow = new Date(now);
  tomorrow.setDate(now.getDate() + 1);
  if (at.toDateString() === now.toDateString())
    return translate(chat, "schedule.today", { time });
  if (at.toDateString() === tomorrow.toDateString())
    return translate(chat, "schedule.tomorrowAt", { time });
  return formatMoment(at.getTime() / 1000, "f", now);
}
