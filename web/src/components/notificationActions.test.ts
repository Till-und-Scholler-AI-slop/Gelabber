import { afterEach, describe, expect, it, vi } from "vitest";

import { formatUntil } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  LEVELS,
  MUTES,
  mutedLine,
  restoring,
  rowBell,
} from "./notificationActions.ts";

describe("notification choices", () => {
  afterEach(() => {
    vi.useRealTimers();
    setLocale("de", { persist: false });
  });

  it("names the end of a mute in the interface's language", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 10, 3, 9, 0));
    const today = new Date(2026, 10, 3, 14, 30).toISOString();
    const later = new Date(2026, 10, 5, 14, 30).toISOString();

    expect(formatUntil(today)).toBe("14:30 Uhr");
    expect(formatUntil(later)).toBe("Do., 5. Nov., 14:30 Uhr");
    expect(mutedLine(null)).toBe("Stumm, bis du es aufhebst");

    setLocale("en", { persist: false });
    expect(formatUntil(today)).toBe("14:30");
    expect(formatUntil(later)).toBe("Thu 5 Nov, 14:30");
    expect(mutedLine(today)).toBe("Muted until 14:30");
  });

  it("reads the mute and level names when they are shown", () => {
    expect(MUTES.map((mute) => mute.short)).toEqual([
      "15 Min.",
      "1 Std.",
      "8 Std.",
      "24 Std.",
      "Bis zum Einschalten",
    ]);
    expect(MUTES.map((mute) => mute.minutes)).toEqual([
      15,
      60,
      480,
      1440,
      undefined,
    ]);
    setLocale("en", { persist: false });
    expect(MUTES[0].label).toBe("15 minutes");
    expect(MUTES[4].short).toBe("Until turned on");
    expect(LEVELS.map((row) => row.label)).toEqual([
      "All messages",
      "Only @mentions",
      "Nothing",
    ]);
  });
});

// GEL-195: "Rückgängig" after a menu change saves the setting as it was.
describe("putting a setting back", () => {
  const now = Date.parse("2026-11-03T14:00:00Z");

  it("restores the level and a mute's own end, not a new full length", () => {
    // Muted until 14:30 before the change; undone at 14:00.
    expect(
      restoring(
        { level: "mentions", muted: true, muted_until: "2026-11-03T14:30:00Z" },
        now,
      ),
    ).toEqual({ level: "mentions", muted: true, mute_minutes: 30 });
    expect(
      restoring({ level: null, muted: true, muted_until: null }, now),
    ).toEqual({ level: null, muted: true });
    expect(
      restoring({ level: "none", muted: false, muted_until: null }, now),
    ).toEqual({ level: "none", muted: false });
  });

  it("does not bring back a mute whose end has passed", () => {
    expect(
      restoring(
        { level: null, muted: true, muted_until: "2026-11-03T13:59:00Z" },
        now,
      ),
    ).toEqual({ level: null, muted: false });
  });
});

describe("a row's crossed bell", () => {
  it("says how long a mute holds, else that the row's own level is Nichts", () => {
    expect(rowBell({ muted_until: null }, "none")).toBe(
      "Stumm, bis du es aufhebst",
    );
    expect(rowBell(null, "none")).toBe("Benachrichtigungen: Nichts");
    expect(rowBell(null, null)).toBeNull();
    expect(rowBell(null, "mentions")).toBeNull();
  });
});
