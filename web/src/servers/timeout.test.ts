import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { activeHold, holdSentence } from "./timeout.ts";

afterEach(() => setLocale("de", { persist: false }));

const now = Date.parse("2026-12-16T18:00:00Z");
const at = (minutes: number) => new Date(now + minutes * 60_000).toISOString();

// GEL-157: one rule says whether the caller may write, react and join
// voice: a timeout (GEL-113) first, then rules not accepted yet (GEL-160),
// then a new member's waiting period.
describe("what holds a member back", () => {
  it("is the timeout while one runs, even when the member also waits", () => {
    expect(
      activeHold({ timeout_until: at(30), waiting_until: at(60) }, now),
    ).toEqual({ kind: "timeout", until: at(30) });
    expect(
      activeHold({ timeout_until: at(-1), waiting_until: at(60) }, now),
    ).toEqual({ kind: "waiting", until: at(60) });
  });

  it("is the rules before the waiting period, after a timeout (GEL-160)", () => {
    const waits = { needs_rules: true, waiting_until: at(60) };
    const hold = activeHold({ timeout_until: at(-1), ...waits }, now);
    expect(hold).toEqual({ kind: "rules" });
    expect(holdSentence(hold!, now)).toBe(
      "Akzeptiere die Regeln, um mitzumachen.",
    );
    expect(activeHold({ timeout_until: at(30), ...waits }, now)?.kind).toBe(
      "timeout",
    );
    expect(activeHold({ ...waits, needs_rules: false }, now)?.kind).toBe(
      "waiting",
    );
  });

  it("is nothing once both ended, or without either", () => {
    expect(
      activeHold({ timeout_until: at(0), waiting_until: at(-5) }, now),
    ).toBeNull();
    expect(
      activeHold({ timeout_until: null, waiting_until: null }, now),
    ).toBeNull();
    expect(activeHold({}, now)).toBeNull();
  });

  it("counts the wait down, rounded up, in minutes, hours or days", () => {
    const left = (minutes: number) =>
      holdSentence({ kind: "waiting", until: at(minutes) }, now);
    expect(left(4.2)).toBe("Du kannst in 5 Minuten schreiben.");
    expect(left(0.1)).toBe("Du kannst in 1 Minute schreiben.");
    expect(left(60)).toBe("Du kannst in 1 Stunde schreiben.");
    expect(left(1440)).toBe("Du kannst in 24 Stunden schreiben.");
    expect(left(7 * 1440)).toBe("Du kannst in 7 Tagen schreiben.");
    setLocale("en", { persist: false });
    expect(left(4)).toBe("You can write in 4 minutes.");
  });
});
