// A friendship's anniversary (GEL-289): the day it began, in the device's
// calendar, a whole number of years later.
import { afterAll, describe, expect, it, vi } from "vitest";

import { anniversaryYears } from "./anniversary.ts";

// Berlin, so a UTC evening is already the next local day.
vi.stubEnv("TZ", "Europe/Berlin");
afterAll(() => vi.unstubAllEnvs());

const day = (year: number, month: number, date: number) =>
  new Date(year, month - 1, date, 12);

describe("anniversaryYears", () => {
  const since = day(2025, 12, 21).toISOString();

  it("counts the years on the day itself", () => {
    expect(anniversaryYears(since, day(2026, 12, 21))).toBe(1);
    expect(anniversaryYears(since, day(2029, 12, 21))).toBe(4);
  });

  it("is not the day before or after", () => {
    expect(anniversaryYears(since, day(2026, 12, 20))).toBeNull();
    expect(anniversaryYears(since, day(2026, 12, 22))).toBeNull();
  });

  it("is none in the first year", () => {
    expect(anniversaryYears(since, day(2025, 12, 21))).toBeNull();
  });

  it("holds a 29 February friendship on 28 February without a leap day", () => {
    const leap = day(2024, 2, 29).toISOString();
    expect(anniversaryYears(leap, day(2025, 2, 28))).toBe(1);
    expect(anniversaryYears(leap, day(2025, 3, 1))).toBeNull();
    expect(anniversaryYears(leap, day(2028, 2, 29))).toBe(4);
    expect(anniversaryYears(leap, day(2028, 2, 28))).toBeNull();
  });

  it("does not move a 28 February friendship in a leap year", () => {
    const plain = day(2025, 2, 28).toISOString();
    expect(anniversaryYears(plain, day(2028, 2, 28))).toBe(3);
    expect(anniversaryYears(plain, day(2028, 2, 29))).toBeNull();
  });

  it("takes the local date of a UTC evening", () => {
    // 23:30 UTC on 20 December is 00:30 on 21 December in Berlin.
    const evening = "2025-12-20T23:30:00Z";
    expect(anniversaryYears(evening, day(2026, 12, 21))).toBe(1);
    expect(anniversaryYears(evening, day(2026, 12, 20))).toBeNull();
  });
});
