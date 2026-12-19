// When a reminder may come, in this device's time zone (GEL-120).

import type { Mark } from "./api.ts";

const MINUTE = 60_000;
/** A year, as the server counts it. */
export const LATEST_REMINDER_MS = 366 * 24 * 60 * MINUTE;

export const REMINDER_PRESETS = [
  "in30Minutes",
  "inHour",
  "in3Hours",
  "tomorrow",
] as const;
export type ReminderPreset = (typeof REMINDER_PRESETS)[number];

/** Tomorrow is the next calendar day at 9:00, whatever the clocks do in
 * between. */
export function presetTime(preset: ReminderPreset, now: Date): Date {
  switch (preset) {
    case "in30Minutes":
      return new Date(now.getTime() + 30 * MINUTE);
    case "inHour":
      return new Date(now.getTime() + 60 * MINUTE);
    case "in3Hours":
      return new Date(now.getTime() + 180 * MINUTE);
    case "tomorrow":
      return new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 9);
  }
}

export const dueCount = (marks: ReadonlyMap<string, Mark> | undefined) =>
  [...(marks?.values() ?? [])].filter((mark) => mark.due).length;
