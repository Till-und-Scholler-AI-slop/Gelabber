import { afterEach, describe, expect, it } from "vitest";

import {
  compareNames,
  formatDate,
  formatNumber,
  formatOClock,
  formatRelative,
  formatTime,
} from "./format.ts";
import { setLocale, setTimeFormat } from "./locale.ts";

afterEach(() => {
  setLocale("de", { persist: false });
  setTimeFormat("auto");
});

const date = new Date(Date.UTC(2026, 10, 10, 15, 4));

describe("format", () => {
  it("formats in German by default and in British English after a switch", () => {
    const options = { timeZone: "UTC" } as const;
    expect(formatNumber(1234.5)).toBe("1.234,5");
    expect(formatDate(date, { ...options, dateStyle: "long" })).toBe(
      "10. November 2026",
    );
    expect(formatTime(date, { ...options, timeStyle: "short" })).toBe("15:04");
    expect(formatRelative(-1, "day", { numeric: "auto" })).toBe("gestern");
    setLocale("en", { persist: false });
    expect(formatNumber(1234.5)).toBe("1,234.5");
    expect(formatDate(date, { ...options, dateStyle: "long" })).toBe(
      "10 November 2026",
    );
    expect(formatTime(date, { ...options, timeStyle: "short" })).toBe("15:04");
    expect(formatRelative(-1, "day", { numeric: "auto" })).toBe("yesterday");
  });

  it.each([
    ["de", "auto", ["14:30", "00:05", "14:30 Uhr"]],
    ["de", "h23", ["14:30", "00:05", "14:30 Uhr"]],
    ["de", "h12", ["2:30 PM", "12:05 AM", "2:30 PM"]],
    ["en", "auto", ["14:30", "00:05", "14:30"]],
    ["en", "h23", ["14:30", "00:05", "14:30"]],
    ["en", "h12", ["2:30 pm", "12:05 am", "2:30 pm"]],
  ] as const)("writes times in %s on the clock %s", (locale, clock, times) => {
    const afternoon = new Date(2026, 10, 5, 14, 30);
    const night = new Date(2026, 10, 5, 0, 5);
    // The formatter of the other clock is cached by now.
    formatTime(afternoon);
    setLocale(locale, { persist: false });
    setTimeFormat(clock);
    expect([
      formatTime(afternoon),
      formatTime(night),
      formatOClock(afternoon),
    ]).toEqual(times);
  });

  it("keeps the rest of a date on a 12-hour clock", () => {
    setTimeFormat("h12");
    const morning = new Date(2026, 0, 5, 9, 7, 3);
    expect(formatDate(morning, { dateStyle: "medium" })).toBe("05.01.2026");
    expect(
      formatDate(morning, { dateStyle: "medium", timeStyle: "short" }),
    ).toBe("05.01.2026, 9:07 AM");
    expect(formatTime(morning, { timeStyle: "medium" })).toBe("9:07:03 AM");
  });

  it("sorts names as the language does", () => {
    expect(["Zoe", "Ömer", "Anna"].sort(compareNames)).toEqual([
      "Anna",
      "Ömer",
      "Zoe",
    ]);
  });
});
