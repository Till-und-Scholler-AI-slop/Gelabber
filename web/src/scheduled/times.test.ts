import {
  afterAll,
  afterEach,
  beforeAll,
  describe,
  expect,
  it,
  vi,
} from "vitest";

import { formatMoment } from "../components/messageTime.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatTime } from "../i18n/format.ts";
import { setLocale, setTimeFormat, type Locale } from "../i18n/locale.ts";
import {
  formatSendAt,
  schedulePresets,
  suggestedTime,
  timeProblem,
} from "./times.ts";

beforeAll(() => void vi.stubEnv("TZ", "Europe/Berlin"));
afterAll(() => void vi.unstubAllEnvs());
afterEach(() => {
  vi.useRealTimers();
  setLocale("de", { persist: false });
  setTimeFormat("auto");
});

const presets = (now: string) =>
  schedulePresets(new Date(now)).map(({ key, at }) => [key, at.toISOString()]);

const labelsAt = (now: string) =>
  schedulePresets(new Date(now)).map(({ key, at }) =>
    translate(chat, `schedule.${key}`, { time: formatTime(at) }),
  );

describe("the menu's times in Europe/Berlin", () => {
  it.each([
    [
      "a Wednesday, to the minute",
      "2026-12-16T14:02:41+01:00",
      ["2026-12-16T14:02:00.000Z", "2026-12-17T08:00:00.000Z"],
      "2026-12-21T08:00:00.000Z",
    ],
    [
      "a Monday: the next one",
      "2026-12-14T08:00:00+01:00",
      ["2026-12-14T08:00:00.000Z", "2026-12-15T08:00:00.000Z"],
      "2026-12-21T08:00:00.000Z",
    ],
    [
      "the end of a month",
      "2026-04-30T12:00:00+02:00",
      ["2026-04-30T11:00:00.000Z", "2026-05-01T07:00:00.000Z"],
      "2026-05-04T07:00:00.000Z",
    ],
    [
      "the end of a year",
      "2026-12-31T23:30:00+01:00",
      ["2026-12-31T23:30:00.000Z", "2027-01-01T08:00:00.000Z"],
      "2027-01-04T08:00:00.000Z",
    ],
    [
      "the evening before summer time",
      "2027-03-27T20:00:00+01:00",
      ["2027-03-27T20:00:00.000Z", "2027-03-28T07:00:00.000Z"],
      "2027-03-29T07:00:00.000Z",
    ],
    [
      "the evening before winter time",
      "2027-10-30T20:00:00+02:00",
      ["2027-10-30T19:00:00.000Z", "2027-10-31T08:00:00.000Z"],
      "2027-11-01T08:00:00.000Z",
    ],
  ])("on %s", (_, now, [inHour, tomorrow], monday) => {
    expect(presets(now)).toEqual([
      ["inHour", inHour],
      ["tomorrow", tomorrow],
      ["monday", monday],
    ]);
  });

  it("names Monday only once on a Sunday, here the night clocks go forward", () => {
    expect(presets("2027-03-28T01:30:00+01:00")).toEqual([
      // 3:30: the hour from 2:00 does not exist.
      ["inHour", "2027-03-28T01:30:00.000Z"],
      ["tomorrow", "2027-03-29T07:00:00.000Z"],
    ]);
  });

  it.each<[Locale, string[], string[]]>([
    [
      "de",
      ["In 1 Std.", "Morgen um 09:00", "Montag um 09:00"],
      ["Mi., 16. Dez., 15:02", "Do., 17. Dez., 09:00", "Mo., 21. Dez., 09:00"],
    ],
    [
      "en",
      ["In 1 h", "Tomorrow at 09:00", "Monday at 09:00"],
      ["Wed 16 Dec, 15:02", "Thu 17 Dec, 09:00", "Mon 21 Dec, 09:00"],
    ],
  ])("read in %s", (locale, labels, days) => {
    setLocale(locale, { persist: false });
    const now = "2026-12-16T14:02:41+01:00";
    // A day of another year is shown with its year.
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(now) });
    const shown = schedulePresets(new Date(now));
    expect(labelsAt(now)).toEqual(labels);
    expect(
      shown.map(({ at }) => formatMoment(at.getTime() / 1000, "f")),
    ).toEqual(days);
  });

  it.each<[Locale, string[]]>([
    ["de", ["In 1 Std.", "Morgen um 9:00 AM", "Montag um 9:00 AM"]],
    ["en", ["In 1 h", "Tomorrow at 9:00 am", "Monday at 9:00 am"]],
  ])("read in %s on a 12-hour clock", (locale, labels) => {
    setLocale(locale, { persist: false });
    setTimeFormat("h12");
    expect(labelsAt("2026-12-16T14:02:41+01:00")).toEqual(labels);
  });
});

describe("the list's times", () => {
  it.each<[Locale, string[]]>([
    ["de", ["Heute, 23:59", "Morgen, 00:00", "Fr., 18. Dez., 00:00"]],
    ["en", ["Today, 23:59", "Tomorrow, 00:00", "Fri 18 Dec, 00:00"]],
  ])("name today and tomorrow in %s", (locale, shown) => {
    setLocale(locale, { persist: false });
    const now = new Date("2026-12-16T14:00:00+01:00");
    expect(
      [
        "2026-12-16T23:59:00+01:00",
        "2026-12-17T00:00:00+01:00",
        "2026-12-18T00:00:00+01:00",
      ].map((at) => formatSendAt(at, now)),
    ).toEqual(shown);
  });
});

describe("the time dialog", () => {
  it.each([
    ["2026-12-16T14:02:41+01:00", "2026-12-16T15:00:00.000Z"],
    ["2026-12-16T14:00:00+01:00", "2026-12-16T14:00:00.000Z"],
    // 2:40 for the first time: an hour later it is 2:40 again.
    ["2027-10-31T02:40:00+02:00", "2027-10-31T02:00:00.000Z"],
  ])("starts from %s at the next full hour an hour ahead", (now, at) => {
    expect(suggestedTime(new Date(now)).toISOString()).toBe(at);
  });

  it("takes a minute to 30 days ahead", () => {
    const now = Date.parse("2026-12-16T13:00:00Z");
    expect(timeProblem(new Date("2026-12-16T13:00:59Z"), now)).toBe("too_soon");
    expect(timeProblem(new Date("2026-12-16T13:01:00Z"), now)).toBeNull();
    expect(timeProblem(new Date("2027-01-15T13:00:00Z"), now)).toBeNull();
    expect(timeProblem(new Date("2027-01-15T13:01:00Z"), now)).toBe("too_late");
    expect(timeProblem(null, now)).toBe("too_soon");
  });
});
