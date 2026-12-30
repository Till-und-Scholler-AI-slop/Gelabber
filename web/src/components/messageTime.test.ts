import { afterEach, describe, expect, it } from "vitest";

import { setLocale, setTimeFormat } from "../i18n/locale.ts";
import type { Message } from "../messages/types.ts";
import {
  dayBreak,
  dayLabel,
  formatFull,
  formatMoment,
  formatMomentFull,
  formatWhen,
} from "./messageTime.ts";

afterEach(() => {
  setLocale("de", { persist: false });
  setTimeFormat("auto");
});

describe("formatWhen", () => {
  const now = new Date(2026, 10, 8, 18, 0);
  const at = (y: number, m: number, d: number) =>
    new Date(y, m, d, 16, 24).toISOString();

  it("names the day only off today and the year only off this year", () => {
    expect(formatWhen(at(2026, 10, 8), now)).toBe("16:24");
    expect(formatWhen(at(2026, 10, 5), now)).toBe("05.11., 16:24");
    expect(formatWhen(at(2026, 9, 8), now)).toBe("08.10., 16:24");
    expect(formatWhen(at(2025, 10, 8), now)).toBe("08.11.2025, 16:24");
  });

  it("writes dates the British way in English", () => {
    setLocale("en", { persist: false });
    expect(formatWhen(at(2026, 10, 8), now)).toBe("16:24");
    expect(formatWhen(at(2026, 10, 5), now)).toBe("05/11, 16:24");
    expect(formatWhen(at(2025, 10, 8), now)).toBe("08/11/2025, 16:24");
  });
});

describe("dayBreak", () => {
  it("falls between two local days, and before the first message", () => {
    const at = (month: number, day: number, hour: number) =>
      ({
        created_at: new Date(2026, month, day, hour).toISOString(),
      }) as Message;
    expect(dayBreak(undefined, at(9, 5, 8))).toBe(true);
    expect(dayBreak(at(9, 5, 0), at(9, 5, 23))).toBe(false);
    expect(dayBreak(at(9, 5, 23), at(9, 6, 0))).toBe(true);
    expect(dayBreak(at(9, 5, 8), at(10, 5, 8))).toBe(true);
  });
});

describe("dayLabel and formatFull", () => {
  it("follow the language", () => {
    const today = new Date().toISOString();
    const day = new Date(2025, 9, 21, 14, 2).toISOString();
    expect(dayLabel(today)).toBe("Heute");
    expect(dayLabel(day)).toBe("Dienstag, 21. Oktober 2025");
    expect(formatFull(day)).toBe("Dienstag, 21. Oktober 2025 um 14:02");
    setLocale("en", { persist: false });
    expect(dayLabel(today)).toBe("Today");
    // ICU versions differ on the comma after the weekday.
    expect(dayLabel(day)).toMatch(/^Tuesday,? 21 October 2025$/);
    expect(formatFull(day)).toMatch(/^Tuesday,? 21 October 2025 at 14:02$/);
  });
});

describe("a time in a message (GEL-338)", () => {
  const now = new Date(2026, 10, 20, 18, 0);
  const at = (y: number, m: number, d: number, h: number) =>
    new Date(y, m, d, h).getTime() / 1000;
  const soon = at(2026, 10, 20, 20);

  it("reads as a time, a date with the time, or from now", () => {
    expect(formatMoment(soon, "t", now)).toBe("20:00");
    expect(formatMoment(soon, "f", now)).toBe("Fr., 20. Nov., 20:00");
    expect(formatMoment(at(2025, 10, 21, 20), "f", now)).toBe(
      "Fr., 21. Nov. 2025, 20:00",
    );
    expect(formatMoment(soon, "R", now)).toBe("in 2 Stunden");
    expect(formatMoment(at(2026, 10, 17, 18), "R", now)).toBe("vor 3 Tagen");
    const morning = new Date(2026, 10, 20, 5);
    const tomorrow = at(2026, 10, 21, 20);
    expect(formatMoment(tomorrow, "R", morning)).toBe("morgen");
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    expect(formatMoment(soon, "t", now)).toBe("20:00");
    // ICU versions differ on the comma after the weekday.
    expect(formatMoment(soon, "f", now)).toMatch(/^Fri,? 20 Nov, 20:00$/);
    expect(formatMoment(soon, "R", now)).toBe("in 2 hours");
  });

  it("names the time zone in full", () => {
    expect(formatMomentFull(soon)).toMatch(
      /^Freitag, 20\. November 2026 um 20:00 \S+$/,
    );
  });
});

describe("the account's time format (GEL-260)", () => {
  const now = new Date(2026, 10, 8, 18, 0);
  const sent = new Date(2026, 10, 5, 14, 2);
  const read = () => [
    formatWhen(sent.toISOString(), now),
    formatFull(sent.toISOString()),
    formatMoment(sent.getTime() / 1000, "t", now),
    formatMoment(sent.getTime() / 1000, "f", now),
  ];

  it.each(["auto", "h23"] as const)("%s keeps 24 hours", (format) => {
    setTimeFormat(format);
    expect(read()).toEqual([
      "05.11., 14:02",
      "Donnerstag, 5. November 2026 um 14:02",
      "14:02",
      "Do., 5. Nov., 14:02",
    ]);
  });

  it("h12 writes 12 hours", () => {
    setTimeFormat("h12");
    expect(read()).toEqual([
      "05.11., 2:02 PM",
      "Donnerstag, 5. November 2026 um 2:02 PM",
      "2:02 PM",
      "Do., 5. Nov., 2:02 PM",
    ]);
    expect(formatMomentFull(sent.getTime() / 1000)).toMatch(
      /^Donnerstag, 5\. November 2026 um 2:02 PM \S+$/,
    );
    setLocale("en", { persist: false });
    expect(
      read().map((text) =>
        text.replace("Thursday,", "Thursday").replace("Thu,", "Thu"),
      ),
    ).toEqual([
      "05/11, 2:02 pm",
      "Thursday 5 November 2026 at 2:02 pm",
      "2:02 pm",
      "Thu 5 Nov, 2:02 pm",
    ]);
  });
});
