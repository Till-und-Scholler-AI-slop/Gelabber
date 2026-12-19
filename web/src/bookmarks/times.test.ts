import { afterAll, beforeAll, expect, it, vi } from "vitest";

import { presetTime, REMINDER_PRESETS } from "./times.ts";

beforeAll(() => void vi.stubEnv("TZ", "Europe/Berlin"));
afterAll(() => void vi.unstubAllEnvs());

it.each([
  [
    "a Saturday",
    "2026-12-19T14:02:41+01:00",
    [
      "2026-12-19T13:32:41.000Z",
      "2026-12-19T14:02:41.000Z",
      "2026-12-19T16:02:41.000Z",
      "2026-12-20T08:00:00.000Z",
    ],
  ],
  [
    "the end of a year, after midnight's tomorrow",
    "2026-12-31T23:45:00+01:00",
    [
      "2026-12-31T23:15:00.000Z",
      "2026-12-31T23:45:00.000Z",
      "2027-01-01T01:45:00.000Z",
      "2027-01-01T08:00:00.000Z",
    ],
  ],
  [
    "the evening before summer time",
    "2027-03-27T20:00:00+01:00",
    [
      "2027-03-27T19:30:00.000Z",
      "2027-03-27T20:00:00.000Z",
      "2027-03-27T22:00:00.000Z",
      "2027-03-28T07:00:00.000Z",
    ],
  ],
])("offers the four times in Europe/Berlin on %s", (_, now, times) => {
  expect(
    REMINDER_PRESETS.map((preset) =>
      presetTime(preset, new Date(now)).toISOString(),
    ),
  ).toEqual(times);
});
