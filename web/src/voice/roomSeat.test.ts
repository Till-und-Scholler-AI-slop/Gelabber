import { afterEach, describe, expect, it } from "vitest";

import { clearToasts, useToasts } from "../components/toasts.ts";
import { onSeatRefused } from "./roomSeat.ts";

const refuse = (e: string, r: string | undefined = "voice_seat") =>
  onSeatRefused({ op: "err", e, r, s: "s1", c: "sofa" });
const said = () => useToasts.getState().toasts.map((toast) => toast.message);

afterEach(clearToasts);

describe("a refused seat (GEL-205)", () => {
  it("says nothing when someone else was faster", () => {
    refuse("conflict");
    refuse("forbidden", "voice_status");
    expect(said()).toEqual([]);
  });

  it("says when it was one change too many", () => {
    refuse("rate_limited");
    expect(said()).toEqual([
      "Du hast gerade zu oft den Platz gewechselt. Warte einen Moment.",
    ]);
  });
});
