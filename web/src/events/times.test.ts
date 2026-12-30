import { afterAll, afterEach, beforeAll, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { endOf, eventTime, hasBegun } from "./times.ts";

beforeAll(() => void vi.stubEnv("TZ", "Europe/Berlin"));
afterAll(() => void vi.unstubAllEnvs());
afterEach(() => setLocale("de", { persist: false }));

const now = new Date("2026-12-23T12:00:00Z");
const at = (starts_at: string, ends_at: string | null = null) => ({
  starts_at,
  ends_at,
});

it.each([
  ["without an end", at("2026-12-23T19:00:00Z"), "Heute, 20:00"],
  [
    "with an end on the same day",
    at("2026-12-24T19:00:00Z", "2026-12-24T21:30:00Z"),
    "Morgen, 20:00 bis 22:30",
  ],
  [
    "past midnight, which names the other day",
    at("2026-12-23T21:00:00Z", "2026-12-24T01:00:00Z"),
    "Heute, 22:00 bis Morgen, 02:00",
  ],
])("says when an event is in the reader's time zone, %s", (_, event, text) => {
  expect(eventTime(event, now)).toBe(text);
});

it("is over at its end, or two hours after the start without one", () => {
  expect(endOf(at("2026-12-23T19:00:00Z"))).toBe(
    Date.parse("2026-12-23T21:00:00Z"),
  );
  expect(endOf(at("2026-12-23T19:00:00Z", "2026-12-23T23:00:00Z"))).toBe(
    Date.parse("2026-12-23T23:00:00Z"),
  );
});

it("has begun from its start on", () => {
  expect(hasBegun(at("2026-12-23T12:00:00Z"), now)).toBe(true);
  expect(hasBegun(at("2026-12-23T12:00:01Z"), now)).toBe(false);
});
