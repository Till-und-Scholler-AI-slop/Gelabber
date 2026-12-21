import { describe, expect, it } from "vitest";

import { badgesOf, type BadgeFacts } from "./badges.ts";

// The same cases as desktop/client/src/badges.rs.

/** Local noon: the anniversary is by the viewer's calendar. */
const at = (date: string) => new Date(`${date}T12:00:00`);
const badges = (facts: BadgeFacts, now = "2026-12-21") =>
  badgesOf(facts, at(now).getTime()).map((badge) =>
    badge.kind === "age" ? badge.years : badge.kind,
  );
const age = (created: string, now: string) =>
  badges({ created_at: at(created).toISOString() }, now);

describe("the badges of a profile (GEL-106)", () => {
  it.each([
    ["2025-12-22", "2026-12-21", []],
    ["2025-12-21", "2026-12-21", [1]],
    ["2024-12-22", "2026-12-21", [1]],
    ["2024-12-21", "2026-12-21", [2]],
    ["2021-12-22", "2026-12-21", [2]],
    ["2021-12-21", "2026-12-21", [5]],
    ["2001-01-01", "2026-12-21", [5]],
    // A leap day's year is full on 1 March.
    ["2024-02-29", "2025-02-28", []],
    ["2024-02-29", "2025-03-01", [1]],
    // A clock behind the server's.
    ["2026-12-22", "2026-12-21", []],
  ])("an account from %s has on %s the age %j", (created, now, expected) => {
    expect(age(created, now)).toEqual(expected);
  });

  it("puts the operator first, then the owner, then the age", () => {
    const created_at = "2020-01-01T00:00:00Z";
    expect(badges({ created_at, owner: true, operator: true })).toEqual([
      "operator",
      "owner",
      5,
    ]);
    expect(badges({ owner: false, operator: false })).toEqual([]);
    expect(badges({})).toEqual([]);
  });

  it("gives a deactivated account none", () => {
    expect(
      badges({
        created_at: "2020-01-01T00:00:00Z",
        owner: true,
        operator: true,
        deactivated: true,
      }),
    ).toEqual([]);
  });
});
